import XCTest

/// What the app keeps on the device, and where: the stores and the kept sign-in are in the
/// places it shares with its extension for notifications, and what an earlier build left
/// in the app's own places is moved there.
final class KeptTests: AppTest {
    /// Signed in with a build from before there were shared places (`--own-places` plays
    /// one), then started as this build: the account is still there, and so are the keys
    /// of the device, seen by a message in an encrypted room that only they can read.
    /// Nothing is left in the app's own places, and from the shared ones the app comes back
    /// again and again.
    func testWhatAnEarlierBuildKeptMovesToTheSharedPlaces() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "ora\(run)"
        let ora = try await lab.register(me, "ora-secret-1", signedIn: true)
        try await lab.register("pim\(run)", "pim-secret-1")
        let pim = try await Peer.signIn(lab, "pim\(run)", "pim-secret-1")
        let room = "Kiln log \(run)"

        // As the earlier build: signed in, with everything in the app's own places.
        app.launchArguments += ["--own-places"]
        signIn(lab, me, "ora-secret-1")

        // An encrypted room, and a message in it that is read with this device's keys:
        // sent once the device is there to be given the key.
        let roomId = try await pim.client.createRoom(name: room, invite: [ora.userId], encrypted: true, space: nil)
        expandSection("Invites")
        let accept = app.buttons["accept \(room)"]
        XCTAssertTrue(accept.waitForExistence(timeout: 60), "the invitation to \(room)")
        tap(accept, until: element("composer"), "the conversation")
        let composer = element("composer")
        composer.tap()
        composer.typeText("Ora is here")
        app.buttons["send"].tap()
        XCTAssertTrue(message("Ora is here").waitForExistence(timeout: 30), "her own message")
        let timeline = try await pim.client.openTimeline(roomId: roomId, listener: Unheard())
        try await timeline.sendText(text: "Cone 6, held twenty minutes")
        XCTAssertTrue(message("Cone 6, held twenty minutes").waitForExistence(timeout: 60), "the encrypted message, read")
        shot("kept-own-places")

        // This build: what was kept is moved, and the account comes back with its keys, in
        // the conversation that was open (as every new start does). The message is read
        // from what the device kept: the server has it encrypted.
        let row = app.buttons["room \(room)"]
        app.terminate()
        app.launchArguments = []
        app.launch()
        XCTAssertTrue(message("Cone 6, held twenty minutes").waitForExistence(timeout: 60),
                      "the encrypted message, after the move to the shared places")
        shot("kept-shared-places")
        // And a new message is read: the device's keys are whole.
        try await timeline.sendText(text: "Glaze fired clean")
        XCTAssertTrue(message("Glaze fired clean").waitForExistence(timeout: 60), "a new encrypted message, after the move")

        // Nothing is left in the app's own places: a build that looks only there finds no
        // account.
        app.terminate()
        app.launchArguments = ["--own-places"]
        app.launch()
        XCTAssertTrue(app.textFields["server"].waitForExistence(timeout: 30), "the sign-in form, for a build that looks in the app's own places")
        XCTAssertFalse(row.exists, "no room where no account is found")

        // And it was not taken from the shared ones by that: this build comes back again.
        app.terminate()
        app.launchArguments = []
        app.launch()
        XCTAssertTrue(message("Glaze fired clean").waitForExistence(timeout: 60),
                      "the conversation, from the shared places again")
    }

    /// Started before the device was unlocked once after it started, the app cannot read the
    /// keychain (iOS refuses until then, and may start it to have it ready, or for what is
    /// chosen on a notification): `--keychain-closed` plays that, until the test opens it.
    /// The app waits at its start meanwhile, and shows no sign-in form as if no one were
    /// signed in: a sign-in there would make a new device in the place of the one kept. Once
    /// the keychain opens, the account comes back as the same device, and no other is made:
    /// where iOS says it is open, and where the app slept through that and finds it open when
    /// it comes to the front.
    func testASignInKeptWaitsForTheKeychainToOpen() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "uma\(run)"
        let uma = try await lab.register(me, "uma-secret-1", signedIn: true)
        let room = "Drying rack \(run)"
        _ = try await uma.createRoom(named: room, invite: [])
        signIn(lab, me, "uma-secret-1")
        let row = app.buttons["room \(room)"]
        XCTAssertTrue(row.waitForExistence(timeout: 60), "the room")
        // Hers through the API, and the app's.
        let devices = try await deviceIds(of: uma)
        XCTAssertEqual(devices.count, 2, "two devices: \(devices)")

        for (opening, how) in [("net.oele.smaltino.tests.keychain-opens", "iOS says the keychain is open"),
                               ("net.oele.smaltino.tests.keychain-opens-quietly", "the app comes to the front")] {
            app.terminate()
            app.launchArguments = ["--keychain-closed"]
            app.launch()
            XCTAssertTrue(element("loading").waitForExistence(timeout: 30), "the start, waiting (\(how))")
            XCTAssertFalse(app.textFields["server"].waitForExistence(timeout: 8), "no sign-in form while the keychain is closed (\(how))")
            XCTAssertFalse(row.exists, "no rooms either: nothing is known of the account yet (\(how))")
            XCTAssertTrue(element("loading").exists, "still waiting (\(how))")
            shot(opening.hasSuffix("quietly") ? "keychain-closed-quietly" : "keychain-closed")

            CFNotificationCenterPostNotification(CFNotificationCenterGetDarwinNotifyCenter(),
                                                 CFNotificationName(opening as CFString), nil, nil, true)
            if opening.hasSuffix("quietly") {
                // Not a word from iOS: still waiting, until the app comes to the front again.
                XCTAssertFalse(row.waitForExistence(timeout: 5), "nothing before the app comes to the front")
                XCUIDevice.shared.press(.home)
                let away = app.wait(for: .runningBackground, timeout: 30) || app.state == .runningBackgroundSuspended
                XCTAssertTrue(away, "the app, off the screen")
                try await Task.sleep(for: .seconds(2))
                app.activate()
            }
            XCTAssertTrue(row.waitForExistence(timeout: 60), "the room, once the keychain opens (\(how))")
            XCTAssertFalse(app.textFields["server"].exists, "no sign-in form (\(how))")
            let now = try await deviceIds(of: uma)
            XCTAssertEqual(Set(now), Set(devices), "the same device, and no new one (\(how))")
        }
        shot("keychain-opened")
    }

    /// The account's devices, as the server lists them.
    private func deviceIds(of someone: Someone) async throws -> [String] {
        let answer = try await someone.lab.call("GET", "/_matrix/client/v3/devices", token: someone.token)
        return (answer["devices"] as? [[String: Any]] ?? []).compactMap { $0["device_id"] as? String }
    }

    /// The language chosen with an earlier build, which kept it in the app's own settings,
    /// is still spoken by this build, which keeps it in the settings it shares with its
    /// extension for notifications (where a notification's words are chosen by it); and it
    /// is taken from the app's own once it is in the shared ones.
    func testTheLanguageChosenWithAnEarlierBuildIsCarriedOver() async throws {
        let lab = try Lab()
        let me = "nel\(Lab.run)"
        try await lab.register(me, "nel-secret-1")

        // As the earlier build: Dutch chosen, in the app's own settings.
        app.launchArguments += ["--own-places"]
        signIn(lab, me, "nel-secret-1")
        XCTAssertTrue(showing("No conversations yet.").waitForExistence(timeout: 60), "an empty room list")
        openSettings()
        reach(element("language-nl"), "the languages")
        element("language-nl").tap()
        XCTAssertTrue(app.navigationBars["Instellingen"].waitForExistence(timeout: 10), "the settings, in Dutch")
        closeAccount()

        // This build: still Dutch, now from the shared settings.
        app.terminate()
        app.launchArguments = []
        app.launch()
        XCTAssertTrue(showing("Nog geen gesprekken.").waitForExistence(timeout: 60), "Dutch, after the move to the shared settings")
        shot("language-carried-over")

        // The earlier build again finds nothing in its own places: no account, so the
        // sign-in form, and no language chosen, so in the device's (English).
        app.terminate()
        app.launchArguments = ["--own-places"]
        app.launch()
        XCTAssertTrue(app.textFields["server"].waitForExistence(timeout: 30), "the sign-in form, for a build that looks in the app's own places")
        XCTAssertTrue(app.textFields["username"].exists, "a field for the username")
        XCTAssertEqual(app.buttons["sign-in"].label, "Sign in", "the sign-in form in the device's language")
    }
}

/// Listens to a timeline and does nothing with it: the peer only writes.
private final class Unheard: TimelineListener, @unchecked Sendable {
    func onUpdate(items: [TimelineItem]) {}
}
