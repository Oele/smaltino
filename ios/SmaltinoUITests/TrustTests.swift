import XCTest

/// A new sign-in to an account that has a device already: it proves it is the same person,
/// with the account's recovery key or by comparing emoji with the other device, or starts
/// over with a new identity. As Android's TrustTest.
final class TrustTests: AppTest {
    /// The account's first device, which vouches for itself.
    private func firstDevice(_ lab: Lab, _ name: String, _ password: String) async throws -> Peer {
        try await lab.register(name, password)
        let first = try await Peer.signIn(lab, name, password)
        try await eventually("the first device to vouch for itself", seconds: 60) { first.security?.device == .verified }
        return first
    }

    /// Signs in on the app as a second device, and goes where it is told it is not verified.
    private func signInUnverified(_ lab: Lab, _ name: String, _ password: String) {
        signIn(lab, name, password)
        let verify = element("notice Verify")
        XCTAssertTrue(verify.waitForExistence(timeout: 60), "word that this device is not verified")
        XCTAssertTrue(showing("Confirm it is you to read your message history on this device.").exists)
        tap(verify, until: showing("This device is not verified yet."), "the security screen")
    }

    func testTheRecoveryKeyVerifiesANewSignIn() async throws {
        let lab = try Lab()
        let name = "cas\(Lab.run)"
        let first = try await firstDevice(lab, name, "cas-secret-1")
        let key = try await first.client.newRecoveryKey()
        try await eventually("recovery to be set up") { first.security?.recovery == .enabled }

        signInUnverified(lab, name, "cas-secret-1")
        shot("unverified")
        let entry = element("recovery-key-entry")
        entry.tap()
        entry.typeText(key)
        element("verify-with-key").tap()
        XCTAssertTrue(element("device-verified").waitForExistence(timeout: 60), "this device verified")
        shot("verified")
    }

    /// With the recovery key lost and no other device at hand, the new sign-in starts over
    /// with a new identity: asked once more, then the password (a wrong one refused); it comes
    /// out verified, and a recovery key is offered. The first device is vouched for no more.
    func testStartingOverWithANewIdentity() async throws {
        let lab = try Lab()
        let name = "nia\(Lab.run)"
        let first = try await firstDevice(lab, name, "nia-secret-1")
        _ = try await first.client.newRecoveryKey()
        try await eventually("recovery to be set up") { first.security?.recovery == .enabled }

        signInUnverified(lab, name, "nia-secret-1")
        element("reset-identity").tap()
        // (Asked once more in an alert, as Android's and the web's dialog.)
        XCTAssertTrue(showing("people who verified you are told").waitForExistence(timeout: 10), "what starting over means")
        // (An alert's button is found twice, the one in the other: the first of them.)
        let start = app.alerts.buttons["reset-start"].firstMatch
        XCTAssertTrue(start.waitForExistence(timeout: 10), "starting over, asked in an alert")
        start.tap()
        let password = app.secureTextFields["reset-password"]
        XCTAssertTrue(password.waitForExistence(timeout: 30), "the password asked for")
        password.tap()
        password.typeText("not the password")
        element("reset-confirm").tap()
        XCTAssertTrue(showing("not this account's password").waitForExistence(timeout: 30), "a wrong password refused")
        password.tap()
        password.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: 20) + "nia-secret-1")
        element("reset-confirm").tap()
        XCTAssertTrue(element("create-recovery-key").waitForExistence(timeout: 60), "a recovery key offered")
        try await eventually("the first device no longer vouched for") { first.security?.device == .unverified }
    }

    func testComparingEmojiWithAnotherDeviceVerifiesANewSignIn() async throws {
        let lab = try Lab()
        let name = "dee\(Lab.run)"
        let first = try await firstDevice(lab, name, "dee-secret-1")

        signInUnverified(lab, name, "dee-secret-1")
        element("verify-with-device").tap()
        XCTAssertTrue(element("verification-waiting").waitForExistence(timeout: 30), "word to accept on the other device")

        // The first device is asked, and accepts.
        try await eventually("the request at the first device") {
            if case .requested = first.verification { return true }
            return false
        }
        try await first.client.acceptVerification()

        // Both show the same emoji.
        XCTAssertTrue(element("verification-compare").waitForExistence(timeout: 30), "the emoji")
        try await eventually("the emoji at the first device") {
            if case .comparing = first.verification { return true }
            return false
        }
        guard case let .comparing(theirs, _) = first.verification else { return XCTFail("no emoji") }
        XCTAssertEqual(theirs.count, 7, "seven emoji")
        let shown = app.descendants(matching: .any).matching(identifier: "emoji").allElementsBoundByIndex.map(\.label)
        XCTAssertEqual(shown.count, 7, "seven emoji shown: \(shown)")
        for (one, label) in zip(theirs, shown) {
            XCTAssertTrue(label.contains(one.description), "\(label) is not \(one.description)")
        }
        shot("emoji")
        // The way out first, plain (that they do not match is an answer, not danger), and
        // the main answer last, filled, at the line's end.
        answers(app.buttons["verification-no-match"], then: app.buttons["verification-match"], "the answers to the emoji")
        notRed(app.buttons["verification-no-match"], "that they do not match")

        element("verification-match").tap()
        try await first.client.confirmVerification()
        XCTAssertTrue(element("verification-done").waitForExistence(timeout: 60), "the outcome")
        element("verification-continue").tap()
        // Vouched for now. The account has no recovery key, so what the screen offers next is
        // to make one.
        XCTAssertTrue(element("create-recovery-key").waitForExistence(timeout: 60), "the offer of a recovery key")
    }

    /// Makes an account with an encrypted room of its own, through the API: with the token of
    /// its registration, a device that has no keys and reads nothing. The app's sign-in is
    /// then the one device that can read the room.
    private func accountWithEncryptedRoom(_ lab: Lab, _ name: String, _ password: String, room: String) async throws {
        let someone = try await lab.register(name, password, signedIn: true)
        _ = try await lab.call("POST", "/_matrix/client/v3/createRoom", [
            "name": room, "preset": "private_chat",
            "initial_state": [["type": "m.room.encryption", "state_key": "", "content": ["algorithm": "m.megolm.v1.aes-sha2"]]],
        ], token: someone.token)
    }

    /// Chooses light, dark or black (as the segment says it) in the settings, and comes back
    /// to the rooms.
    private func appearance(_ which: String) {
        openSettings()
        let choices = app.segmentedControls["appearance"]
        reach(choices, "the choice of light or dark")
        choices.buttons[which].tap()
        XCTAssertTrue(choices.buttons[which].isSelected, "\(which), chosen")
        closeAccount()
    }

    /// Opens the account and touches "Sign out", drawn up to it.
    private func askToSignOut() {
        openAccount()
        reach(app.buttons["sign-out"], "Sign out")
        app.buttons["sign-out"].tap()
    }

    /// Signing out asks first what it would cost, as on Android and the web. The account's
    /// only device without recovery: the messages are lost for good, unless recovery is set up
    /// first, which leads back to the question. With a recovery key: whether the user has it,
    /// which is checked on the question's own sheet, a mistyped one refused. "Cancel" keeps the
    /// session; "Sign out" signs out.
    func testSigningOutAsksAboutTheRecoveryKey() async throws {
        let lab = try Lab()
        let name = "tove\(Lab.run)"
        try await accountWithEncryptedRoom(lab, name, "tove-secret-1", room: "Kiln")
        signIn(lab, name, "tove-secret-1")
        XCTAssertTrue(app.buttons["room Kiln"].waitForExistence(timeout: 60), "the room, in the list")
        askToSignOut()
        let strong = app.alerts["Sign out without recovery?"]
        XCTAssertTrue(strong.waitForExistence(timeout: 30), "the strongest warning")
        XCTAssertTrue(showing("your encrypted messages are lost for good").exists, "what it costs")
        shot("signout-last-device-light")
        strong.buttons["sign-out-set-up"].firstMatch.tap()
        let create = element("create-recovery-key")
        XCTAssertTrue(create.waitForExistence(timeout: 30), "the way to a recovery key")
        create.tap()
        let made = element("recovery-key")
        XCTAssertTrue(made.waitForExistence(timeout: 60), "the key")
        let key = made.label.trimmingCharacters(in: .whitespacesAndNewlines)
        XCTAssertFalse(key.isEmpty, "the key, read")
        app.buttons["I have saved it"].tap()

        // Back at signing out, which now asks whether the user has the key.
        let question = element("sign-out-key-question")
        XCTAssertTrue(question.waitForExistence(timeout: 30), "the question about the key")
        shot("signout-key-needed-light")
        element("sign-out-check").tap()
        // (Hidden as it is typed, as a password is: a secure field, until its eye shows it.)
        let field = app.secureTextFields["sign-out-key"]
        XCTAssertTrue(field.waitForExistence(timeout: 10), "the field for the key")
        field.tap()
        field.typeText(String(key.dropLast()) + (key.hasSuffix("a") ? "b" : "a"))
        element("sign-out-check").tap()
        XCTAssertTrue(element("sign-out-key-wrong").waitForExistence(timeout: 30), "a mistyped key refused")
        shot("signout-key-wrong-light")
        // (Touched at its end: a touch at its middle puts the cursor in the middle of the key.)
        field.coordinate(withNormalizedOffset: CGVector(dx: 0.98, dy: 0.5)).tap()
        field.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: key.count + 4) + key + "\n")
        XCTAssertTrue(element("sign-out-key-right").waitForExistence(timeout: 30), "the right key taken (by Return)")
        XCTAssertFalse(element("sign-out-check").exists, "nothing left to check")
        shot("signout-key-right-light")

        // "Cancel" keeps the session, also over a new start.
        app.buttons["sign-out-cancel"].tap()
        XCTAssertTrue(question.waitForNonExistence(timeout: 10), "the question gone")
        closeAccount()
        app.terminate()
        app.launchArguments = ["--mute"]
        app.launch()
        XCTAssertTrue(app.buttons["room Kiln"].waitForExistence(timeout: 60), "still signed in after a new start")

        // The same question in dark and in black; then "Sign out" signs out.
        for (which, look) in [("Dark", "dark"), ("Black", "black")] {
            appearance(which)
            askToSignOut()
            XCTAssertTrue(question.waitForExistence(timeout: 30), "the question about the key, \(look)")
            shot("signout-key-needed-\(look)")
            if look == "black" { break }
            app.buttons["sign-out-cancel"].tap()
            XCTAssertTrue(question.waitForNonExistence(timeout: 10), "the question gone, \(look)")
            closeAccount()
        }
        app.buttons["sign-out-confirm"].tap()
        XCTAssertTrue(app.textFields["server"].waitForExistence(timeout: 60), "the sign-in form")
    }

    /// Another device of the account left, without recovery: the lighter question. Once that
    /// device has signed out too, this is the only one, and signing out "anyway" signs out.
    func testSigningOutWarnsWhenEncryptedMessagesWouldBeLost() async throws {
        let lab = try Lab()
        let name = "ulla\(Lab.run)"
        try await accountWithEncryptedRoom(lab, name, "ulla-secret-1", room: "Glazes")
        let other = try await Peer.signIn(lab, name, "ulla-secret-1")
        signIn(lab, name, "ulla-secret-1")
        XCTAssertTrue(app.buttons["room Glazes"].waitForExistence(timeout: 60), "the room, in the list")
        let lighter = app.alerts["Sign out?"]
        for (which, look) in [("Light", "light"), ("Dark", "dark"), ("Black", "black")] {
            if look != "light" { appearance(which) }
            askToSignOut()
            XCTAssertTrue(lighter.waitForExistence(timeout: 30), "the lighter question, \(look)")
            XCTAssertTrue(showing("stay readable on your other devices only").exists, "where the messages stay")
            shot("signout-other-devices-\(look)")
            lighter.buttons["sign-out-cancel"].firstMatch.tap()
            XCTAssertTrue(lighter.waitForNonExistence(timeout: 10), "the question gone, \(look)")
            closeAccount()
        }

        // The other device signs out; once this one has heard (a sync later), it is the last.
        try await other.client.logout()
        let strong = app.alerts["Sign out without recovery?"]
        openAccount()
        reach(app.buttons["sign-out"], "Sign out")
        let until = Date().addingTimeInterval(60)
        while true {
            app.buttons["sign-out"].tap()
            XCTAssertTrue(app.alerts.firstMatch.waitForExistence(timeout: 30), "a question")
            if strong.exists { break }
            XCTAssertLessThan(Date(), until, "still not the only device after the other signed out")
            lighter.buttons["sign-out-cancel"].firstMatch.tap()
            XCTAssertTrue(lighter.waitForNonExistence(timeout: 10), "the lighter question gone")
            try await Task.sleep(for: .seconds(1))
        }
        shot("signout-last-device-black")
        // Cancelled, nothing happens; in dark, signing out "anyway" signs out.
        strong.buttons["sign-out-cancel"].firstMatch.tap()
        XCTAssertTrue(strong.waitForNonExistence(timeout: 10), "the warning gone")
        closeAccount()
        appearance("Dark")
        askToSignOut()
        XCTAssertTrue(strong.waitForExistence(timeout: 30), "the strongest warning, dark")
        shot("signout-last-device-dark")
        strong.buttons["sign-out-anyway"].firstMatch.tap()
        XCTAssertTrue(app.textFields["server"].waitForExistence(timeout: 60), "the sign-in form")
    }
}
