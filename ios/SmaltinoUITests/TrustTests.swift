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

    /// An account's first device has nothing to be confirmed with: its rooms show at once.
    func testTheFirstDeviceDoesNotNeedConfirmation() async throws {
        let lab = try Lab()
        let name = "fia\(Lab.run)"
        try await lab.register(name, "fia-secret-1")
        signIn(lab, name, "fia-secret-1")
        XCTAssertTrue(element("notice Set up recovery").waitForExistence(timeout: 60), "the first device verified itself")
        XCTAssertFalse(element("device-check-title").exists || element("notice Verify").exists)
    }

    /// Who cannot confirm a new device goes on without: told first what that means, and by the
    /// room list that it is still to be done, also after a start of the app.
    func testContinuingWithoutConfirmationKeepsTheWarning() async throws {
        let lab = try Lab()
        let name = "ira\(Lab.run)"
        try await accountWithEncryptedRoom(lab, name, "ira-secret-1", room: "Glazes")
        let first = try await Peer.signIn(lab, name, "ira-secret-1")
        try await eventually("the first device verified", seconds: 60) { first.security?.device == .verified }
        signIn(lab, name, "ira-secret-1", device: .confirm)
        let room = app.buttons["room Glazes"]
        let help = element("cannot-confirm")
        let later = element("continue-unconfirmed")
        XCTAssertFalse(room.exists)
        XCTAssertTrue(showing("Confirm it is you to read your message history on this device.").exists)
        // The account has no recovery key, and is not asked for one.
        XCTAssertTrue(element("no-recovery-key").exists && element("verify-with-device").exists)
        XCTAssertFalse(element("recovery-key-entry").exists || element("verify-with-key").exists, "no field for a key there is not")
        XCTAssertTrue(element("device-check-sign-out").exists)
        XCTAssertEqual(help.label, "Can't confirm?")
        shot("confirm-device")

        if !help.isHittable { reach(help, "help with confirmation") }
        tap(help, until: later, "help before continuing")
        XCTAssertTrue(showing("Some messages may be unreadable. You can verify this device later in your account.").exists)
        XCTAssertEqual(later.label, "Continue without confirming")
        XCTAssertFalse(room.exists)
        shot("confirm-help")
        tap(element("device-check-back"), until: help, "back to verification")
        XCTAssertFalse(room.exists || later.exists)
        tap(help, until: later, "the way out")
        tap(later, until: room, "the rooms after a deliberate choice")
        let verify = element("notice Verify")
        XCTAssertTrue(verify.waitForExistence(timeout: 60), "the warning remains")
        shot("confirm-later")

        app.terminate()
        app.launchArguments = ["--mute"]
        app.launch()
        XCTAssertTrue(room.waitForExistence(timeout: 60), "a restored device is not asked again")
        XCTAssertFalse(element("device-check-title").exists)
        tap(verify, until: element("verify-with-device"), "verification is still offered")
        XCTAssertFalse(element("recovery-key-entry").exists)
        XCTAssertTrue(element("security-close").exists)
    }

    /// Another device's offer to verify this one shows in the step; turned down, the step stays,
    /// and signing out from it leads back to the form.
    func testAnIncomingVerificationCanBeDeclinedBeforeSignOut() async throws {
        let lab = try Lab()
        let name = "liv\(Lab.run)"
        let mine = try await lab.register(name, "liv-secret-1", signedIn: true)
        let first = try await Peer.signIn(lab, name, "liv-secret-1")
        try await eventually("the first device verified", seconds: 60) { first.security?.device == .verified }
        signIn(lab, name, "liv-secret-1", device: .confirm)
        let response = try await lab.call("GET", "/_matrix/client/v3/devices", token: mine.token)
        let devices = try XCTUnwrap(response["devices"] as? [[String: Any]])
        let appDevice = devices.first { ($0["display_name"] as? String)?.hasPrefix("Smaltino on") == true }
        let id = try XCTUnwrap(appDevice?["device_id"] as? String)
        // The first device learns the new one's keys over sync.
        try await eventually("the first device can offer verification", seconds: 60) {
            do {
                try await first.client.requestVerificationOf(deviceId: id)
                return true
            } catch { return false }
        }
        XCTAssertTrue(element("verification-accept").waitForExistence(timeout: 60), "the incoming offer")
        XCTAssertFalse(app.buttons["account"].exists)
        shot("confirm-incoming")
        tap(app.buttons["That is not me"], until: element("verify-with-device"), "declining keeps the step open")
        XCTAssertFalse(app.buttons["account"].exists || element("device-check-continue").exists)
        let asked = app.alerts["Sign out?"]
        tap(element("device-check-sign-out"), until: asked, "signing out before opening the rooms, asked first")
        asked.buttons["device-check-sign-out-confirm"].firstMatch.tap()
        XCTAssertTrue(app.textFields["server"].waitForExistence(timeout: 60), "the sign-in form")
    }

    /// Where no recovery key and no other device is left, the step says so and lets go on; the
    /// account's Security page then has starting over, and nothing that cannot work.
    func testWithNothingToConfirmWithTheStepSaysSo() async throws {
        let lab = try Lab()
        let name = "uno\(Lab.run)"
        let first = try await firstDevice(lab, name, "uno-secret-1")
        try await first.client.logout()
        signIn(lab, name, "uno-secret-1", device: .alone)
        let alone = element("nothing-confirms")
        XCTAssertTrue(alone.waitForExistence(timeout: 60), "that nothing can confirm this device")
        notNowToSavingThePassword()
        XCTAssertFalse(app.buttons["account"].exists, "no room list before that")
        let useless = ["recovery-key-entry", "verify-with-key", "verify-with-device", "cannot-confirm"]
        XCTAssertFalse(useless.contains { element($0).exists }, "nothing that cannot work")
        shot("confirm-nothing")
        tap(element("continue-unconfirmed"), until: app.buttons["account"], "the room list")
        let startOver = element("notice Start over")
        XCTAssertTrue(startOver.waitForExistence(timeout: 60), "the warning remains, with the way that is left")
        XCTAssertFalse(element("notice Verify").exists, "nothing asked for that cannot be done")
        tap(startOver, until: alone, "the same on the security screen")
        XCTAssertTrue(element("reset-identity").exists, "the way that is left")
        XCTAssertFalse(useless.contains { element($0).exists }, "nothing that cannot work")
        shot("security-nothing")
    }

    func testTheRecoveryKeyVerifiesANewSignIn() async throws {
        let lab = try Lab()
        let name = "cas\(Lab.run)"
        let first = try await firstDevice(lab, name, "cas-secret-1")
        let key = try await first.client.newRecoveryKey()
        try await eventually("recovery to be set up") { first.security?.recovery == .enabled }

        signIn(lab, name, "cas-secret-1", device: .confirm)
        shot("unverified")
        let entry = element("recovery-key-entry")
        entry.tap()
        entry.typeText(key)
        element("verify-with-key").tap()
        XCTAssertTrue(element("device-verified").waitForExistence(timeout: 60), "this device verified")
        shot("verified")
        tap(element("device-check-continue"), until: app.buttons["account"], "the verified device enters the room list")
        XCTAssertFalse(element("notice Verify").exists || element("device-check-title").exists)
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

        signIn(lab, name, "nia-secret-1", device: .later)
        let verify = element("notice Verify")
        XCTAssertTrue(verify.waitForExistence(timeout: 60), "word that this device is not verified")
        XCTAssertTrue(showing("Confirm it is you to read your message history on this device.").exists)
        tap(verify, until: showing("This device is not verified yet."), "the security screen")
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

    /// The account's identity is replaced on another device: this one, confirmed before, says so
    /// and on which device, over the list and after a new start. "No" leads to what to do: that
    /// device signed out, which stands first, then the password, and last starting over with a new
    /// identity, which is asked about first; nothing is chosen or done by itself. "Yes" leads to
    /// confirming this device again, after which nothing is said any more.
    func testAConfirmedDeviceSaysThatTheIdentityWasReplaced() async throws {
        let lab = try Lab()
        let name = "oda\(Lab.run)"
        try await lab.register(name, "oda-secret-1")
        signIn(lab, name, "oda-secret-1")
        XCTAssertTrue(element("notice Set up recovery").waitForExistence(timeout: 60), "this device confirmed")
        XCTAssertFalse(element("identity-replaced").exists)
        let other = try await Peer.signIn(lab, name, "oda-secret-1")
        try await eventually("the other device not confirmed") { other.security?.device == .unverified }
        if try await other.client.resetIdentity() != .done {
            try await other.client.confirmIdentityReset(password: "oda-secret-1")
        }
        let key = try await other.client.newRecoveryKey()

        let words = element("identity-replaced-words")
        XCTAssertTrue(words.waitForExistence(timeout: 60), "word that the identity was replaced")
        XCTAssertTrue(words.label.contains("Your account's identity was replaced"), words.label)
        XCTAssertTrue(words.label.contains("Was that you, on “test peer”?"), words.label)
        XCTAssertFalse(showing("Confirm it is you to read").exists)
        for which in ["Light", "Dark"] {
            appearance(which)
            XCTAssertTrue(words.waitForExistence(timeout: 10))
            shot("identity-replaced-\(which.lowercased())")
        }
        app.terminate()
        app.launchArguments = ["--mute"]
        app.launch()
        XCTAssertTrue(words.waitForExistence(timeout: 60), "the question after a new start")
        XCTAssertTrue(words.label.contains("Was that you, on “test peer”?"), words.label)

        tap(app.buttons["replaced-no"], until: element("not-me-steps"), "what to do")
        XCTAssertTrue(showing("Select “test peer” below and sign it out").exists)
        XCTAssertFalse(element("reset-identity").exists || app.buttons["sign out chosen"].exists, "nothing further, and nothing chosen")
        let suspect = element("device \(other.client.deviceId())")
        XCTAssertTrue(suspect.waitForExistence(timeout: 60), "that device, listed")
        XCTAssertEqual(element("devices suspect").label, "Where it was probably done")
        XCTAssertLessThan(suspect.frame.minY, element("devices current").frame.minY, "that device stands before this one")
        shot("identity-replaced-no")
        if !suspect.isHittable { reach(suspect, "that device") }
        suspect.tap()
        tap(app.buttons["sign out chosen"], until: app.secureTextFields["sign-out password"], "the password asked for")
        app.secureTextFields["sign-out password"].tap()
        app.secureTextFields["sign-out password"].typeText("oda-secret-1")
        app.buttons["sign out confirm"].tap()
        XCTAssertTrue(showing("“test peer” is signed out.").waitForExistence(timeout: 60), "word that it is signed out")
        tap(element("not-me-password"), until: element("password-old"), "the password to be changed")
        element("cancel").tap()
        XCTAssertTrue(showing("Then start over with a new identity.").exists, "the last step")
        let last = element("not-me-start-over")
        if !last.isHittable { reach(last, "the way to it") }
        tap(last, until: showing("Do this once nobody else is signed in to your account."), "what starting over means here")
        XCTAssertTrue(app.alerts.buttons["reset-start"].firstMatch.exists)
        shot("identity-replaced-start-over")
        app.alerts.buttons["Cancel"].firstMatch.tap()
        XCTAssertTrue(element("replaced-note").waitForExistence(timeout: 10), "the security page under it")
        element("security-close").tap()

        // (Still asked: signing it out settles nothing by itself.)
        closeAccount()
        XCTAssertTrue(words.waitForExistence(timeout: 10), "the question once more")
        tap(app.buttons["replaced-yes"], until: element("replaced-note"), "what happened, in full")
        shot("identity-replaced-yes")
        let entry = element("recovery-key-entry")
        if !entry.isHittable { reach(entry, "the field for the recovery key") }
        entry.tap()
        entry.typeText(key)
        element("verify-with-key").tap()
        XCTAssertTrue(element("device-verified").waitForExistence(timeout: 60), "this device confirmed again")
        element("security-close").tap()
        XCTAssertTrue(app.buttons["account"].waitForExistence(timeout: 10))
        XCTAssertFalse(element("identity-replaced").exists, "nothing said any more")
    }

    func testComparingEmojiWithAnotherDeviceVerifiesANewSignIn() async throws {
        let lab = try Lab()
        let name = "dee\(Lab.run)"
        let first = try await firstDevice(lab, name, "dee-secret-1")

        signIn(lab, name, "dee-secret-1", device: .confirm)
        let other = element("verify-with-device")
        if !other.isHittable { reach(other, "verify with another device") }
        other.tap()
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
        // Vouched for now: on to the rooms, which offer what is left to do, a recovery key.
        XCTAssertTrue(element("notice Set up recovery").waitForExistence(timeout: 60), "the rooms, with the offer of recovery")
        XCTAssertFalse(element("notice Verify").exists)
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
        openSettings("appearance")
        let choices = app.segmentedControls["appearance"]
        reach(choices, "the choice of light or dark")
        choices.buttons[which].tap()
        XCTAssertTrue(choices.buttons[which].isSelected, "\(which), chosen")
        closeAccount()
    }

    /// Opens the account and touches "Sign out", drawn up to it.
    private func askToSignOut() {
        openSettings()
        reach(app.buttons["sign-out"], "Sign out")
        app.buttons["sign-out"].tap()
    }

    /// Signing out is always asked first, also where nothing can be lost: a short question with
    /// the account's name. "Cancel" keeps the session, "Sign out" signs out.
    func testSigningOutIsAskedFirstWhereNothingCanBeLost() async throws {
        let lab = try Lab()
        let name = "nell\(Lab.run)"
        let me = try await lab.register(name, "nell-secret-1")
        signIn(lab, name, "nell-secret-1")
        let asked = app.alerts["Sign out?"]
        for (which, look) in [("Light", "light"), ("Dark", "dark"), ("Black", "black")] {
            if look != "light" { appearance(which) }
            askToSignOut()
            XCTAssertTrue(asked.waitForExistence(timeout: 30), "the question, \(look)")
            XCTAssertTrue(asked.staticTexts["You are signing out of \(me.userId) on this device."].exists, "of which account")
            shot("signout-nothing-lost-\(look)")
            if look == "black" { break }
            asked.buttons["sign-out-cancel"].firstMatch.tap()
            XCTAssertTrue(asked.waitForNonExistence(timeout: 10), "the question gone, \(look)")
            XCTAssertTrue(app.buttons["sign-out"].isEnabled, "still signed in")
            closeAccount()
        }
        asked.buttons["sign-out-confirm"].firstMatch.tap()
        XCTAssertTrue(app.textFields["server"].waitForExistence(timeout: 60), "the sign-in form")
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
        signIn(lab, name, "ulla-secret-1", device: .later)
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
        openSettings()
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
