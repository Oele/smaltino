import XCTest

/// What the settings gained from the comparison with Element X: the eye that shows what is
/// typed in a field that hides it (a password, the recovery key), typing kept to oneself, the
/// people one ignores with a way to stop ignoring each, and About's privacy policy and
/// open-source licences. As on Android (SettingsExtrasTest.kt) and the web.
final class SettingsExtrasTests: AppTest {
    /// A password is hidden as it is typed, at signing in and in the account's own fields; its
    /// eye shows it ("Show password"), and hides it again ("Hide password"); what was typed
    /// holds through both, and signs in.
    func testTheEyeShowsAPasswordAndHidesItAgain() async throws {
        let lab = try Lab()
        let me = "ivy\(Lab.run)"
        try await lab.register(me, "ivy-secret-1")

        app.launch()
        let server = app.textFields["server"]
        XCTAssertTrue(server.waitForExistence(timeout: 30), "the sign-in form")
        server.tap()
        server.typeText(lab.url)
        app.textFields["username"].tap()
        app.textFields["username"].typeText(me)
        let hidden = app.secureTextFields["password"]
        hidden.tap()
        hidden.typeText("ivy-secret-")
        let eye = app.buttons["password-reveal"]
        XCTAssertTrue(eye.exists, "the eye at the password's end")
        XCTAssertEqual(eye.label, "Show password", "what the eye does, as VoiceOver says it")
        XCTAssertNotEqual(hidden.value as? String, "ivy-secret-", "the password hidden as it is typed")
        eye.tap()
        let shown = app.textFields["password"]
        XCTAssertTrue(shown.waitForExistence(timeout: 10), "the password shown")
        XCTAssertEqual(shown.value as? String, "ivy-secret-", "what was typed, readable")
        XCTAssertEqual(eye.label, "Hide password", "the eye now hides it")
        shown.typeText("1")
        XCTAssertEqual(shown.value as? String, "ivy-secret-1", "typing continues without another tap")
        shot("password-shown")
        eye.tap()
        XCTAssertTrue(app.secureTextFields["password"].waitForExistence(timeout: 10), "hidden again")
        XCTAssertNotEqual(hidden.value as? String, "ivy-secret-1", "the password is hidden again")
        XCTAssertEqual(eye.label, "Show password")
        app.buttons["sign-in"].tap()
        XCTAssertTrue(app.navigationBars.firstMatch.waitForExistence(timeout: 60), "signed in with what was typed")
        notNowToSavingThePassword()

        // The account's own: changing the password asks for the one it has, with its eye.
        openSettings("account")
        reach(element("change-password"), "the way to another password")
        element("change-password").tap()
        write("ivy-secret-1", in: "password-old")
        let oldEye = app.buttons["password-old-reveal"]
        XCTAssertTrue(oldEye.waitForExistence(timeout: 10), "the eye of the password the account has")
        XCTAssertEqual(oldEye.label, "Show password")
        oldEye.tap()
        let old = app.textFields["password-old"]
        XCTAssertTrue(old.waitForExistence(timeout: 10), "that password shown")
        XCTAssertEqual(old.value as? String, "ivy-secret-1")
        XCTAssertTrue(app.secureTextFields["password-new"].exists, "the new one still hidden: each field its own")
        shot("change-password-shown")
    }

    /// The recovery key, typed on a device that is not verified yet, is hidden as a password
    /// is ("Show recovery key"); shown, it is what was typed, and it verifies the device.
    func testTheRecoveryKeyIsHiddenUntilShown() async throws {
        let lab = try Lab()
        let name = "kim\(Lab.run)"
        try await lab.register(name, "kim-secret-1")
        let first = try await Peer.signIn(lab, name, "kim-secret-1")
        try await eventually("the first device to vouch for itself", seconds: 60) { first.security?.device == .verified }
        let key = try await first.client.newRecoveryKey()
        try await eventually("recovery to be set up") { first.security?.recovery == .enabled }

        signIn(lab, name, "kim-secret-1", device: .later)
        let verify = element("notice Verify")
        XCTAssertTrue(verify.waitForExistence(timeout: 60), "word that this device is not verified")
        tap(verify, until: showing("This device is not verified yet."), "the security screen")
        let entry = app.secureTextFields["recovery-key-entry"]
        XCTAssertTrue(entry.waitForExistence(timeout: 30), "the field for the key, hidden as it is typed")
        entry.tap()
        entry.typeText(key)
        let eye = app.buttons["recovery-key-entry-reveal"]
        XCTAssertEqual(eye.label, "Show recovery key")
        eye.tap()
        let shown = element("recovery-key-entry")
        try await eventually("the key shown", seconds: 10) { shown.elementType != .secureTextField }
        XCTAssertEqual(shown.value as? String, key, "what was typed, readable")
        XCTAssertEqual(eye.label, "Hide recovery key")
        shot("recovery-key-shown")
        element("verify-with-key").tap()
        XCTAssertTrue(element("device-verified").waitForExistence(timeout: 60), "this device verified with it")
    }

    /// Typing kept to oneself: the other in the room sees nothing while this one writes; the
    /// choice holds over a new start; switched on again, they see it.
    func testTypingCanBeKeptToOneself() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "tia\(run)"
        // (Tia through the API too, to read what her account keeps.)
        let tia = try await lab.register(me, "tia-secret-1", signedIn: true)
        let uri = try await lab.register("uri\(run)", "uri-secret-1", signedIn: true)
        let room = "Kiln \(run)"
        let roomId = try await uri.createRoom(named: room, invite: [tia.userId])
        try await uri.send("the kiln is hot", to: roomId)

        signIn(lab, me, "tia-secret-1")
        expandSection("Invites")
        let accept = app.buttons["accept \(room)"]
        XCTAssertTrue(accept.waitForExistence(timeout: 60), "the invitation to \(room)")
        openSettings("privacy")
        XCTAssertTrue(isOn(toggle("typing-notices")), "others see one typing, as an account comes")
        flip("typing-notices")
        XCTAssertTrue(showing("Off: others do not see when you are typing.").exists, "what that means")
        shot("typing-off")
        closeAccount()
        let kept = "/_matrix/client/v3/user/\(escaped(tia.userId))/account_data/net.oele.smaltino.privacy"
        try await eventually("the account to keep typing to itself") {
            let privacy = try? await lab.call("GET", kept, token: tia.token)
            return privacy?["typing_notices"] as? Bool == false
        }

        tap(accept, until: message("the kiln is hot"), "Uri's message")
        let composer = element("composer")
        composer.tap()
        composer.typeText("Nobody sees me write")
        for _ in 0..<8 {
            let typing = try await uri.typists(in: roomId)
            XCTAssertFalse(typing.contains(tia.userId), "Uri sees Tia typing although she keeps it to herself")
            try await Task.sleep(for: .milliseconds(750))
            composer.typeText(".")
        }
        app.buttons["send"].tap()
        XCTAssertTrue(message("Nobody sees me write").waitForExistence(timeout: 30), "the message sent")

        // Kept over a new start (with the account: the core asks the server's account data).
        app.terminate()
        app.launchArguments = []
        app.launch()
        XCTAssertTrue(message("Nobody sees me write").waitForExistence(timeout: 60), "the conversation, after a new start")
        app.navigationBars.buttons.firstMatch.tap()
        openSettings("privacy")
        XCTAssertFalse(isOn(toggle("typing-notices")), "still kept to oneself after a new start")
        flip("typing-notices")
        XCTAssertTrue(isOn(toggle("typing-notices")), "on again")
        closeAccount()

        tap(app.buttons["room \(room)"], until: element("composer"), "the conversation")
        element("composer").tap()
        element("composer").typeText("Now you see me")
        try await eventually("Uri sees Tia typing") { try await uri.typists(in: roomId).contains(tia.userId) }
    }

    /// The people one ignores, in the settings: by name, with their Matrix ID; one let go,
    /// the list is empty, and the server's list too.
    func testTheIgnoredAreListedAndLetGo() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "ines\(run)"
        let ines = try await lab.register(me, "ines-secret-1", signedIn: true)
        let vik = try await lab.register("vik\(run)", "vik-secret-1", signedIn: true)
        _ = try await lab.call("PUT", "/_matrix/client/v3/profile/\(escaped(vik.userId))/displayname",
                               ["displayname": "Vik Vos"], token: vik.token)
        let ignoredList = "/_matrix/client/v3/user/\(escaped(ines.userId))/account_data/m.ignored_user_list"
        _ = try await lab.call("PUT", ignoredList, ["ignored_users": [vik.userId: [String: Any]()]], token: ines.token)

        signIn(lab, me, "ines-secret-1")
        openSettings("privacy")
        reach(element("ignored-people"), "the way to the people ignored")
        let stop = app.buttons["unignore-\(vik.userId)"]
        tap(element("ignored-people"), until: stop, "the people ignored")
        XCTAssertTrue(showing("You do not see what the people you ignore write").exists, "what ignoring means")
        let row = showing("Vik Vos")
        XCTAssertTrue(row.exists && row.label.contains(vik.userId), "Vik, by name and ID: \(row.exists ? row.label : "-")")
        XCTAssertEqual(stop.label, "Stop ignoring Vik Vos", "who is let go, as VoiceOver says it")
        shot("ignored-people")
        stop.tap()
        XCTAssertTrue(element("ignored-none").waitForExistence(timeout: 30), "nobody ignored any more")
        XCTAssertFalse(stop.exists, "Vik, gone from the list")
        try await eventually("the server's list without Vik") {
            let list = try await lab.call("GET", ignoredList, token: ines.token)
            return (list["ignored_users"] as? [String: Any] ?? [:]).isEmpty
        }
        shot("ignored-none")
    }

    /// About and help, in the settings: the privacy policy, and the open-source licences of
    /// what the app holds, from the build (the core's crates, the Swift packages).
    func testAboutHasThePrivacyPolicyAndTheLicences() async throws {
        let lab = try Lab()
        let me = "ula\(Lab.run)"
        try await lab.register(me, "ula-secret-1")
        signIn(lab, me, "ula-secret-1")
        openSettings("about")
        let licences = element("about-licences")
        reach(licences, "the licences, under About")
        let privacy = element("about-privacy").label
        for word in ["Privacy policy", "smaltino.org/privacy"] {
            XCTAssertTrue(privacy.contains(word), "the privacy policy says \(word): \(privacy)")
        }
        XCTAssertTrue(licences.label.contains("Open-source licences"), licences.label)
        shot("about-privacy-licences")
        tap(licences, until: element("licences-intro"), "the licences")
        XCTAssertTrue(element("licences-intro").label.contains("Apache License 2.0"), "the app's own licence")
        XCTAssertTrue(element("licences-source").label.contains("github.com/Oele/smaltino"), "the way to the source code")
        XCTAssertTrue(element("licences-core").waitForExistence(timeout: 10), "the core's crates")
        shot("licences")
        for (part, licence) in [("matrix-sdk", "Apache-2.0"), ("client-sdk-swift", "Apache-2.0")] {
            let row = element("licence-\(part)")
            down(to: row, part)
            XCTAssertTrue(row.label.contains(licence), "\(part) under \(licence): \(row.label)")
        }
        XCTAssertTrue(element("licences-libraries").exists || element("licence-client-sdk-swift").exists, "the libraries of the app")
    }

    /// Draws a long page up, without flinging it, until `row` is in sight.
    private func down(to row: XCUIElement, _ what: String) {
        let window = app.windows.firstMatch
        for _ in 0..<80 {
            if row.exists && row.isHittable { return }
            window.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.8))
                .press(forDuration: 0.05, thenDragTo: window.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.2)),
                       withVelocity: .slow, thenHoldForDuration: 0.1)
        }
        XCTAssertTrue(row.exists && row.isHittable, "\(what), found down the page")
    }

    private func escaped(_ part: String) -> String {
        part.addingPercentEncoding(withAllowedCharacters: .alphanumerics.union(CharacterSet(charactersIn: "-._~")))!
    }
}
