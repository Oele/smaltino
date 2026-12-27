import XCTest

/// Several accounts on one device, as Android's AccountsTest has them: a second one added
/// from the account's page (and the way back without one), each with its own rooms, one
/// on screen at a time and switched between, all of them still signed in (an account put
/// aside hears what was sent to it meanwhile once it is shown again), the one shown last
/// coming back at a new start, and one signed out while the other stays. Their homeservers
/// each wake the device; a notification of the account that is not on screen opens it.
/// And what a build with one account kept is taken over as the first of several.
final class AccountsTests: AppTest {
    private let gateway = "https://push.invalid/_matrix/push/v1/notify"
    private let springboard = XCUIApplication(bundleIdentifier: "com.apple.springboard")

    func testASecondAccountIsAddedSwitchedBetweenAndSignedOut() async throws {
        let lab = try Lab()
        let run = Lab.run
        let ada = try await lab.register("ada\(run)", "ada-secret-1", signedIn: true)
        let bea = try await lab.register("bea\(run)", "bea-secret-1", signedIn: true)
        let adas = "Kiln \(run)"
        let beas = "Glaze \(run)"
        let adaRoom = try await ada.createRoom(named: adas, invite: [])
        let beaRoom = try await bea.createRoom(named: beas, invite: [])
        try await ada.send("The kiln is warm.", to: adaRoom)
        try await bea.send("The glaze is wet.", to: beaRoom)
        let adaRow = app.buttons["room \(adas)"]
        let beaRow = app.buttons["room \(beas)"]

        signIn(lab, "ada\(run)", "ada-secret-1")
        XCTAssertTrue(adaRow.waitForExistence(timeout: 60), "Ada's room")

        // The way to a further account, and back from it without one: Ada as she was.
        openSettings("account")
        let add = element("add-account")
        reach(add, "the way to add an account")
        shot("accounts-one")
        add.tap()
        let back = app.buttons["back-to-account"]
        XCTAssertTrue(back.waitForExistence(timeout: 30), "the sign-in form, with the way back")
        XCTAssertEqual(back.label, "Back to \(ada.userId)")
        shot("accounts-adding")
        back.tap()
        XCTAssertTrue(adaRow.waitForExistence(timeout: 30), "Ada's rooms again")

        // Bea added: her rooms are on screen, and none of Ada's.
        addAccount(lab, "bea\(run)", "bea-secret-1")
        XCTAssertTrue(beaRow.waitForExistence(timeout: 60), "Bea's room, once she is added")
        XCTAssertFalse(adaRow.exists, "Ada's room among Bea's")
        shot("accounts-second")

        // Ada among the accounts on Bea's screen; switched to, her rooms are on screen.
        openSettings("account")
        XCTAssertEqual(element("own-name-shown").label, "bea\(run)", "Bea's own account screen")
        let toAda = element("switch-account \(ada.userId)")
        reach(element("add-account"), "the accounts, whole")
        reach(toAda, "the way to Ada's account")
        shot("accounts-listed")
        toAda.tap()
        XCTAssertTrue(adaRow.waitForExistence(timeout: 60), "Ada's room, switched to")
        XCTAssertFalse(beaRow.exists, "Bea's room among Ada's")

        // Ada syncs, and Bea, put aside, is still signed in: what she was sent meanwhile is
        // there when she is shown again.
        try await bea.send("Sent while Ada was shown.", to: beaRoom)
        try await ada.send("The kiln is hot.", to: adaRoom)
        tap(adaRow, until: message("The kiln is hot."), "Ada's conversation, with what came")
        app.navigationBars.buttons.element(boundBy: 0).tap()
        switchAccount(to: bea.userId, until: beaRow)
        tap(beaRow, until: message("Sent while Ada was shown."), "Bea's conversation, with what came while she was put aside")
        shot("accounts-put-aside-heard")
        app.navigationBars.buttons.element(boundBy: 0).tap()
        XCTAssertTrue(beaRow.waitForExistence(timeout: 30), "Bea's rooms")

        // A new start comes back to the account that was shown last; the other one is
        // brought back when it is switched to.
        app.terminate()
        app.launchArguments = ["--mute"]
        app.launch()
        XCTAssertTrue(beaRow.waitForExistence(timeout: 60), "Bea's room, after a new start")
        XCTAssertFalse(adaRow.exists, "Ada's room, after a new start")
        switchAccount(to: ada.userId, until: adaRow)

        // Ada signed out: her device of the app is gone at her server, and Bea comes on
        // screen in her place, not the sign-in form.
        let before = try await deviceIds(of: ada)
        XCTAssertEqual(before.count, 2, "Ada's devices: the lab's and the app's")
        openSettings()
        signOutHere()
        XCTAssertTrue(beaRow.waitForExistence(timeout: 60), "Bea's room, once Ada has signed out")
        XCTAssertFalse(app.textFields["server"].exists, "the sign-in form, with Bea still signed in")
        try await eventually("Ada's device of the app, gone") { try await self.deviceIds(of: ada).count == 1 }
        openSettings("account")
        XCTAssertFalse(element("switch-account \(ada.userId)").exists, "Ada, among the accounts after signing out")
        shot("accounts-one-left")
        closeAccount()

        // Still only Bea after a new start; and signed out too, the sign-in form.
        app.terminate()
        app.launch()
        XCTAssertTrue(beaRow.waitForExistence(timeout: 60), "Bea's room, after a new start")
        openSettings("account")
        XCTAssertFalse(element("switch-account \(ada.userId)").exists, "Ada, after a new start")
        signOutHere()
        XCTAssertTrue(app.textFields["server"].waitForExistence(timeout: 30), "the sign-in form, with nobody signed in")
        XCTAssertFalse(app.buttons["back-to-account"].exists, "a way back, with nobody to go back to")
    }

    /// When the last account shown cannot be decoded, the other opens. Both are still
    /// listed, and the form for the unreadable sign-in offers a way back.
    func testAnUndecodableSignInCanBeSelectedBesideAWorkingAccount() async throws {
        let lab = try Lab()
        let run = Lab.run
        let ada = try await lab.register("ada\(run)", "ada-secret-1", signedIn: true)
        let bea = try await lab.register("bea\(run)", "bea-secret-1", signedIn: true)
        let adas = "Kiln \(run)"
        let beas = "Glaze \(run)"
        _ = try await ada.createRoom(named: adas, invite: [])
        _ = try await bea.createRoom(named: beas, invite: [])
        let adaRow = app.buttons["room \(adas)"]
        let beaRow = app.buttons["room \(beas)"]
        signIn(lab, "ada\(run)", "ada-secret-1")
        XCTAssertTrue(adaRow.waitForExistence(timeout: 60), "Ada's room")
        addAccount(lab, "bea\(run)", "bea-secret-1")
        XCTAssertTrue(beaRow.waitForExistence(timeout: 60), "Bea on screen last")

        app.terminate()
        app.launchArguments = ["--mute", "--kept-undecodable"]
        app.launch()
        XCTAssertTrue(adaRow.waitForExistence(timeout: 60), "Ada's account still opens")
        let problem = element("sign-in-problem")
        switchAccount(to: bea.userId, until: problem)
        XCTAssertTrue(problem.label.contains("could not be read"))
        XCTAssertEqual(app.textFields["username"].value as? String, bea.userId)
        let server = app.textFields["server"]
        XCTAssertTrue(server.isEnabled, "the server can be entered")
        let value = server.value as? String ?? ""
        XCTAssertTrue(value.isEmpty || value == server.placeholderValue, "the last server cannot be assumed for this account")
        let back = app.buttons["back-to-account"]
        XCTAssertEqual(back.label, "Back to \(ada.userId)")
        shot("accounts-undecodable")
        tap(back, until: adaRow, "Ada's room again")

        app.terminate()
        app.launchArguments = ["--mute"]
        app.launch()
        XCTAssertTrue(adaRow.waitForExistence(timeout: 60), "Ada's account after a new start")
        switchAccount(to: bea.userId, until: beaRow)
    }

    /// Notifications on wake the device for every account: the homeserver of each is told of
    /// the device's token, also of the one that is not on screen. A notification of a room
    /// of the account that is not on screen (announced by the app itself, as Apple would:
    /// `--announce`) opens that account, and the room in it. Off, neither homeserver wakes
    /// the device; an account signed out takes only its own away.
    func testANotificationOfTheAccountNotShownOpensThatAccount() async throws {
        let lab = try Lab()
        let run = Lab.run
        let ada = try await lab.register("ada\(run)", "ada-secret-1", signedIn: true)
        let bea = try await lab.register("bea\(run)", "bea-secret-1", signedIn: true)
        let adas = "Kiln \(run)"
        let beas = "Glaze \(run)"
        let adaRoom = try await ada.createRoom(named: adas, invite: [])
        let beaRoom = try await bea.createRoom(named: beas, invite: [])
        try await ada.send("The kiln is warm.", to: adaRoom)
        try await bea.send("The glaze is wet.", to: beaRoom)
        let adaRow = app.buttons["room \(adas)"]
        let beaRow = app.buttons["room \(beas)"]
        let token = String(repeating: "d4", count: 32)
        let pushing = ["--push-gateway", gateway, "--push-token", token]

        app.launchArguments += pushing
        signIn(lab, "ada\(run)", "ada-secret-1")
        XCTAssertTrue(adaRow.waitForExistence(timeout: 60), "Ada's room")
        notifyFromTheNotice()
        try await allowing("Ada's homeserver knows how to wake this device") { try await self.pushkeys(of: ada) == [token] }

        // Bea added, while notifications are on: her homeserver is told too.
        addAccount(lab, "bea\(run)", "bea-secret-1")
        XCTAssertTrue(beaRow.waitForExistence(timeout: 60), "Bea's room")
        try await eventually("Bea's homeserver knows how to wake this device") { try await self.pushkeys(of: bea) == [token] }
        let adas2 = try await pushkeys(of: ada)
        XCTAssertEqual(adas2, [token], "Ada's still, beside Bea's")
        // Each pusher carries a tag of its account's, which comes back with every push for
        // it: one of its own for each, and nothing that tells the gateway who it is.
        let adaTag = try await pushTag(of: ada)
        let beaTag = try await pushTag(of: bea)
        for (tag, someone) in [(adaTag, ada), (beaTag, bea)] {
            XCTAssertEqual(tag?.count, 32, "the tag of \(someone.userId)'s pusher: \(tag ?? "none")")
            XCTAssertTrue(tag?.allSatisfy(\.isHexDigit) ?? false, "the tag of \(someone.userId)'s pusher: \(tag ?? "none")")
        }
        XCTAssertNotEqual(adaTag, beaTag, "the tags of the two accounts")

        // Ada on screen; then a new start, with Bea's room to announce once the app is out
        // of sight. Touched, it opens Bea's account, and her room in it.
        switchAccount(to: ada.userId, until: adaRow)
        app.terminate()
        app.launchArguments = ["--mute"] + pushing + ["--announce", beaRoom]
        app.launch()
        XCTAssertTrue(adaRow.waitForExistence(timeout: 60), "Ada's room, after a new start")
        XCUIDevice.shared.press(.home)
        let announced = springboard.descendants(matching: .any)
            .matching(NSPredicate(format: "label CONTAINS[c] %@", "New message")).firstMatch
        XCTAssertTrue(announced.waitForExistence(timeout: 30), "the notification of Bea's room")
        shot("accounts-notification")
        announced.tap()
        XCTAssertTrue(message("The glaze is wet.").waitForExistence(timeout: 60), "Bea's room, in her account")
        shot("accounts-notification-opened")
        app.navigationBars.buttons.element(boundBy: 0).tap()
        XCTAssertTrue(beaRow.waitForExistence(timeout: 30), "Bea's rooms")
        XCTAssertFalse(adaRow.exists, "Ada's room, with Bea on screen")

        // Off in the settings: neither homeserver wakes the device. On again: both.
        openSettings("notifications")
        flip("notify")
        closeAccount()
        try await eventually("no pusher for either, switched off") {
            let (adas, beas) = (try await self.pushkeys(of: ada), try await self.pushkeys(of: bea))
            return adas.isEmpty && beas.isEmpty
        }
        openSettings("notifications")
        flip("notify")
        closeAccount()
        try await eventually("the pushers of both, switched on again") {
            let (adas, beas) = (try await self.pushkeys(of: ada), try await self.pushkeys(of: bea))
            return adas == [token] && beas == [token]
        }
        let tagsAgain = (try await pushTag(of: ada), try await pushTag(of: bea))
        XCTAssertTrue(tagsAgain == (adaTag, beaTag), "the same tags, switched on again")

        // Bea signed out: her homeserver forgets the device, Ada's still wakes it.
        openSettings()
        signOutHere()
        XCTAssertTrue(adaRow.waitForExistence(timeout: 60), "Ada's room, once Bea has signed out")
        try await eventually("no pusher for Bea after signing out") { try await self.pushkeys(of: bea).isEmpty }
        let left = try await pushkeys(of: ada)
        XCTAssertEqual(left, [token], "Ada's, after Bea signed out")
    }

    /// The device's own list of the emoji picked, which stands in for the account's, is each
    /// account's by itself, as Android's QuickReactionsTest and the web's chat.spec.ts have it:
    /// Bea, added beside Ada, starts from the usual six reactions one touch away, not from what
    /// Ada picked here. And Ada signed out takes her list along: signed in again, once her
    /// account keeps none any more, she too starts from the usual six.
    func testEachAccountHasItsOwnEmojiPickedAndSignedOutTakesThemAlong() async throws {
        let lab = try Lab()
        let run = Lab.run
        let ada = try await lab.register("ada\(run)", "ada-secret-1", signedIn: true)
        let bea = try await lab.register("bea\(run)", "bea-secret-1", signedIn: true)
        let adas = "Kiln \(run)"
        let beas = "Glaze \(run)"
        let adaRoom = try await ada.createRoom(named: adas, invite: [])
        let beaRoom = try await bea.createRoom(named: beas, invite: [])
        try await ada.send("The kiln is warm.", to: adaRoom)
        try await bea.send("The glaze is wet.", to: beaRoom)
        let adaRow = app.buttons["room \(adas)"]
        let beaRow = app.buttons["room \(beas)"]
        let warm = message("The kiln is warm.")
        let wet = message("The glaze is wet.")
        let usual = ["👍", "❤️", "😂", "🎉", "😮", "😢"]

        // Ada picks one from all the emoji: first among hers.
        signIn(lab, "ada\(run)", "ada-secret-1")
        XCTAssertTrue(adaRow.waitForExistence(timeout: 60), "Ada's room")
        tap(adaRow, until: warm, "Ada's conversation")
        press(warm, until: element("react-more"), "the way to more reactions")
        tap(element("react-more"), until: element("emoji-search"), "every emoji, to pick from")
        write("rocket", in: "emoji-search")
        let rocket = app.buttons["rocket"]
        XCTAssertTrue(rocket.waitForExistence(timeout: 30), "the rocket, found")
        rocket.tap()
        XCTAssertTrue(reactionUnder("🚀 1").waitForExistence(timeout: 30), "the rocket under Ada's message")
        press(warm, until: element("react 🚀"), "the rocket among Ada's reactions one touch away")
        XCTAssertEqual(quickOffered().first, "🚀", "Ada's reactions one touch away")
        putActionsAway(element("react 🚀"))
        app.navigationBars.buttons.element(boundBy: 0).tap()

        // Bea, added beside her: the usual six, for all that Ada picked here.
        addAccount(lab, "bea\(run)", "bea-secret-1")
        XCTAssertTrue(beaRow.waitForExistence(timeout: 60), "Bea's room, once she is added")
        tap(beaRow, until: wet, "Bea's conversation")
        press(wet, until: element("react 👍"), "Bea's reactions one touch away")
        // (What her account keeps comes a moment after they are there: none.)
        try await Task.sleep(for: .seconds(2))
        XCTAssertEqual(quickOffered(), usual, "Bea's reactions one touch away")
        shot("accounts-own-emoji")
        putActionsAway(element("react 👍"))

        // A Matrix-only list from Bea's other device, most recent first on the wire
        // and most often first on screen.
        let picked: [[String: Any]] = [["emoji": "🐶", "total": 1], ["emoji": "🐱", "total": 3]]
        try await bea.setAccountData("m.recent_emoji", ["recent_emoji": picked])
        try await eventually("Bea's most frequent reactions from Matrix", seconds: 60) {
            press(wet, until: element("react-more"), "Bea's reactions one touch away")
            defer { putActionsAway(element("react-more")) }
            return quickOffered() == ["🐱", "🐶", "👍", "❤️", "😂", "🎉"]
        }
        app.navigationBars.buttons.element(boundBy: 0).tap()

        // Ada signed out: Bea on screen in her place.
        switchAccount(to: ada.userId, until: adaRow)
        openSettings()
        signOutHere()
        XCTAssertTrue(beaRow.waitForExistence(timeout: 60), "Bea's room, once Ada has signed out")
        // Her account keeps none any more (another device of hers emptied the list), and she
        // signs in again: the usual six, not what this device kept for her before.
        try await ada.setAccountData("m.recent_emoji", ["recent_emoji": [Any]()])
        try await ada.setAccountData("io.element.recent_emoji", ["recent_emoji": [Any]()])
        addAccount(lab, "ada\(run)", "ada-secret-1")
        postponeConfirmation()
        XCTAssertTrue(adaRow.waitForExistence(timeout: 60), "Ada's room, signed in again")
        tap(adaRow, until: warm, "Ada's conversation, signed in again")
        press(warm, until: element("react 👍"), "Ada's reactions one touch away, signed in again")
        try await Task.sleep(for: .seconds(2))
        XCTAssertEqual(quickOffered(), usual, "Ada's reactions one touch away, signed in again")
        putActionsAway(element("react 👍"))
    }

    /// What a build kept that knew of one account only (every build before 2026-11-22),
    /// taken over as the first account: played by `--kept-by-one-account-build`, which has
    /// this build start without anything of its own notes of the accounts, and with the
    /// token told to the homeserver kept as the earlier build kept it. The account is there,
    /// with the keys of its device (a message in an encrypted room, old and new, is read);
    /// the token told before is known (a new one from Apple takes its place at the
    /// homeserver, not beside it); and a second account is added after it.
    func testWhatABuildWithOneAccountKeptIsTakenOverAsTheFirstAccount() async throws {
        let lab = try Lab()
        let run = Lab.run
        let ora = try await lab.register("ora\(run)", "ora-secret-1", signedIn: true)
        try await lab.register("pim\(run)", "pim-secret-1")
        let pim = try await Peer.signIn(lab, "pim\(run)", "pim-secret-1")
        let bea = try await lab.register("bea\(run)", "bea-secret-1", signedIn: true)
        let beas = "Glaze \(run)"
        let beaRoom = try await bea.createRoom(named: beas, invite: [])
        try await bea.send("The glaze is wet.", to: beaRoom)
        let room = "Kiln log \(run)"
        let first = String(repeating: "e5", count: 32)
        let second = String(repeating: "f6", count: 32)

        app.launchArguments += ["--push-gateway", gateway, "--push-token", first]
        signIn(lab, "ora\(run)", "ora-secret-1")
        notifyFromTheNotice()
        try await allowing("the homeserver knows how to wake this device") { try await self.pushkeys(of: ora) == [first] }

        // An encrypted room, and a message in it that is read with this device's keys.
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
        let timeline = try await pim.client.openTimeline(roomId: roomId, listener: AccountsUnheard())
        try await timeline.sendText(text: "Cone 6, held twenty minutes")
        XCTAssertTrue(message("Cone 6, held twenty minutes").waitForExistence(timeout: 60), "the encrypted message, read")

        // As the first start of this build after one that knew of one account: the account
        // is back, in the conversation that was open, with its keys.
        app.terminate()
        app.launchArguments = ["--mute", "--push-gateway", gateway, "--push-token", second, "--kept-by-one-account-build"]
        app.launch()
        XCTAssertTrue(message("Cone 6, held twenty minutes").waitForExistence(timeout: 60),
                      "the encrypted message, after the build with one account")
        shot("accounts-taken-over")
        try await timeline.sendText(text: "Glaze fired clean")
        XCTAssertTrue(message("Glaze fired clean").waitForExistence(timeout: 60), "a new encrypted message, read")
        // The token told before was known as this account's: the new one takes its place,
        // and the pusher has the account's tag now, which that build did not give it.
        try await eventually("the new token in place of the one told before") { try await self.pushkeys(of: ora) == [second] }
        try await eventually("the account's tag on the pusher") { try await self.pushTag(of: ora)?.count == 32 }

        // A second account, after it; and back to the first, which is as it was.
        app.navigationBars.buttons.element(boundBy: 0).tap()
        let oraRow = app.buttons["room \(room)"]
        XCTAssertTrue(oraRow.waitForExistence(timeout: 30), "Ora's rooms")
        addAccount(lab, "bea\(run)", "bea-secret-1")
        XCTAssertTrue(app.buttons["room \(beas)"].waitForExistence(timeout: 60), "Bea's room")
        switchAccount(to: ora.userId, until: oraRow)
        tap(oraRow, until: message("Glaze fired clean"), "Ora's conversation")
        try await timeline.sendText(text: "Unloading at noon")
        XCTAssertTrue(message("Unloading at noon").waitForExistence(timeout: 60), "a new encrypted message, with Bea beside her")
    }

    /// The whole way with Apple in it, for two accounts (as PushTests' tests with Apple,
    /// only when asked for: SMALTINO_IOS_APPLE). The push says whose it is by the tag of
    /// the account its pusher was made with, and the extension reads it as that account's.
    /// A message to the account that is not on screen is said with that account under the
    /// title, and touched, it opens that account. A message in a room both accounts are in
    /// is woken for twice (once for each), and told once as each. And one the homeserver
    /// woke the device for as one account only, in that room, is told as that account's,
    /// not as the one on screen, which is in the room too: what a guess got wrong.
    func testARealNotificationIsReadAsTheAccountItIsFor() async throws {
        guard let real = ProcessInfo.processInfo.environment["SMALTINO_APPLE"], !real.isEmpty else {
            throw XCTSkip("with Apple in it only when asked for: SMALTINO_IOS_APPLE")
        }
        let lab = try Lab()
        let run = Lab.run
        let ada = try await lab.register("ada\(run)", "ada-secret-1", signedIn: true)
        let bea = try await lab.register("bea\(run)", "bea-secret-1", signedIn: true)
        let wim = try await lab.register("wim\(run)", "wim-secret-1", signedIn: true)
        let beas = "Glaze \(run)"
        let both = "Studio \(run)"
        let beaRoom = try await wim.createRoom(named: beas, invite: [bea.userId])
        try await bea.join(beaRoom)
        let shared = try await wim.createRoom(named: both, invite: [ada.userId, bea.userId])
        try await ada.join(shared)
        try await bea.join(shared)
        // (One of Ada's own, to know her list by: the room of both is in Bea's as well.)
        let adas = "Kiln \(run)"
        _ = try await ada.createRoom(named: adas, invite: [])
        let adaRow = app.buttons["room \(adas)"]

        app.launchArguments += ["--push-gateway", real]
        signIn(lab, "ada\(run)", "ada-secret-1")
        XCTAssertTrue(adaRow.waitForExistence(timeout: 60), "Ada's room")
        XCTAssertTrue(app.buttons["room \(both)"].waitForExistence(timeout: 30), "the room of both, among Ada's")
        notifyFromTheNotice()
        let apple: (String) -> Bool = { $0.count >= 64 && $0.allSatisfy(\.isHexDigit) }
        try await allowing("Apple's token at Ada's homeserver") { try await self.pushkeys(of: ada).contains(where: apple) }
        addAccount(lab, "bea\(run)", "bea-secret-1")
        XCTAssertTrue(app.buttons["room \(beas)"].waitForExistence(timeout: 60), "Bea's room")
        try await eventually("the same token at Bea's") {
            let (adas, beas) = (try await self.pushkeys(of: ada), try await self.pushkeys(of: bea))
            return !beas.isEmpty && beas == adas
        }
        switchAccount(to: ada.userId, until: adaRow)

        // Out of sight, with Ada on screen: a message to Bea alone.
        try await leaveTheScreenForApple()
        try await wim.send("Celadon, for Bea.", to: beaRoom)
        let forBea = notified("Celadon, for Bea.", bea.userId)
        XCTAssertTrue(forBea.waitForExistence(timeout: 90), "the notification of Bea's message, as hers")
        Thread.sleep(forTimeInterval: 0.7)
        shot("accounts-real-notification")

        // Touched: Bea's account, and her room in it.
        forBea.tap()
        XCTAssertTrue(message("Celadon, for Bea.").waitForExistence(timeout: 60), "Bea's room, in her account")
        shot("accounts-real-opened")
        app.navigationBars.buttons.element(boundBy: 0).tap()
        XCTAssertTrue(app.buttons["room \(beas)"].waitForExistence(timeout: 30), "Bea's rooms")
        XCTAssertFalse(adaRow.exists, "Ada's room, with Bea on screen")

        // Out of sight again, in the room of both: each account is woken, and each told once.
        try await leaveTheScreenForApple()
        try await wim.send("The studio opens at nine.", to: shared)
        var seen = Set<String>()
        let until = Date().addingTimeInterval(90)
        while seen.count < 2 && Date() < until {
            for someone in [ada.userId, bea.userId] where notified("The studio opens at nine.", someone).exists {
                if seen.insert(someone).inserted { shot("accounts-real-shared-\(seen.count)") }
            }
        }
        XCTAssertEqual(seen, [ada.userId, bea.userId], "a notification of the room of both, as each account's")

        // Still out of sight, with Bea on screen, in the room of both: the homeserver wakes
        // the device for Ada only (Bea's has forgotten it here, as when her settings or
        // parental control keep a message still). The push is Ada's by its tag, and told as
        // hers; asked first, as a guess would, Bea would have told it as her own.
        try await forgetPushers(of: bea)
        try await wim.send("The kiln cools overnight.", to: shared)
        let forAda = notified("The kiln cools overnight.", ada.userId)
        XCTAssertTrue(forAda.waitForExistence(timeout: 90), "the notification woken for Ada alone, as hers")
        Thread.sleep(forTimeInterval: 0.7)
        shot("accounts-real-by-tag")
        XCTAssertFalse(notified("The kiln cools overnight.", bea.userId).exists, "the notification woken for Ada alone, as Bea's")
        forAda.tap()
        XCTAssertTrue(message("The kiln cools overnight.").waitForExistence(timeout: 60), "the room of both, in Ada's account")
        app.navigationBars.buttons.element(boundBy: 0).tap()
        XCTAssertTrue(adaRow.waitForExistence(timeout: 30), "Ada's rooms, once touched")
    }

    /// Read on another device while the app is out of sight: a homeserver says so with a push
    /// of how much is still unread, which names no event. iOS wakes the app for it, and the
    /// notification of what was read goes without the app being opened; that of the other
    /// account stays. And the number on the icon is that of both accounts together, whichever
    /// of them a push was for. With Apple in it, as above. (The test asks the gateway itself for
    /// the push, as a homeserver does: Synapse sends such a push, Asaroton did not yet in
    /// December 2026.)
    func testWhatWasReadElsewhereGoesWhileTheAppIsOutOfSight() async throws {
        guard let real = ProcessInfo.processInfo.environment["SMALTINO_APPLE"], !real.isEmpty else {
            throw XCTSkip("with Apple in it only when asked for: SMALTINO_IOS_APPLE")
        }
        let lab = try Lab()
        let run = Lab.run
        let ada = try await lab.register("ada\(run)", "ada-secret-1", signedIn: true)
        let bea = try await lab.register("bea\(run)", "bea-secret-1", signedIn: true)
        let wim = try await lab.register("wim\(run)", "wim-secret-1", signedIn: true)
        let (adas, beas) = ("Kiln \(run)", "Glaze \(run)")
        let adaRoom = try await wim.createRoom(named: adas, invite: [ada.userId])
        try await ada.join(adaRoom)
        let beaRoom = try await wim.createRoom(named: beas, invite: [bea.userId])
        try await bea.join(beaRoom)
        let adaRow = app.buttons["room \(adas)"]

        app.launchArguments += ["--push-gateway", real]
        signIn(lab, "ada\(run)", "ada-secret-1")
        XCTAssertTrue(adaRow.waitForExistence(timeout: 60), "Ada's room")
        notifyFromTheNotice()
        try await allowing("Apple's token at Ada's homeserver") {
            try await self.pushkeys(of: ada).contains { $0.count >= 64 && $0.allSatisfy(\.isHexDigit) }
        }
        addAccount(lab, "bea\(run)", "bea-secret-1")
        XCTAssertTrue(app.buttons["room \(beas)"].waitForExistence(timeout: 60), "Bea's room")
        try await eventually("a tag for each at their homeserver") {
            let (one, other) = (try await self.pushTag(of: ada), try await self.pushTag(of: bea))
            return one != nil && other != nil && one != other
        }
        // Each says that it is not alone here, Ada's too, which was when she signed in: iOS is
        // not to put one's number on the icon, and at nothing take the other's notifications.
        try await eventually("both say there are several") {
            for someone in [ada, bea] {
                guard (try await someone.pushers().first?["data"] as? [String: Any])?["several"] as? Bool == true else { return false }
            }
            return true
        }
        switchAccount(to: ada.userId, until: adaRow)

        // One message for each, out of sight: two on the icon.
        try await leaveTheScreenForApple()
        let said = try await wim.send("Cone six, for Ada.", to: adaRoom)
        XCTAssertTrue(notified("Cone six, for Ada.", ada.userId).waitForExistence(timeout: 90), "the notification of Ada's message")
        try await wim.send("Celadon, for Bea.", to: beaRoom)
        XCTAssertTrue(notified("Celadon, for Bea.", bea.userId).waitForExistence(timeout: 90), "the notification of Bea's message")
        try await eventually("two on the icon, one of each account", seconds: 20) { self.onIcon() == 2 }

        // Ada reads hers on another device: it goes here, unopened, and Bea's stays.
        let event = said.addingPercentEncoding(withAllowedCharacters: .alphanumerics)!
        let room = adaRoom.addingPercentEncoding(withAllowedCharacters: .alphanumerics)!
        _ = try await lab.call("POST", "/_matrix/client/v3/rooms/\(room)/receipt/m.read/\(event)", [:], token: ada.token)
        try await sayUnread(0, for: ada, through: real)
        try await eventually("Bea's one on the icon", seconds: 60) { self.onIcon() == 1 }
        try await Task.sleep(for: .seconds(5))
        XCTAssertNotEqual(app.state, .runningForeground, "the app, still out of sight")
        // (Not while its banner is still there, which would be taken hold of instead.)
        let hers = notified("Celadon, for Bea.", bea.userId)
        XCTAssertTrue(hers.waitForNonExistence(timeout: 30), "the banner gone by itself")
        for _ in 0..<3 where !hers.exists {
            pullDownNotifications()
            _ = hers.waitForExistence(timeout: 5)
        }
        XCTAssertTrue(hers.exists, "Bea's notification, which stays")
        XCTAssertFalse(notified("Cone six, for Ada.", ada.userId).exists, "Ada's, read on another device")
        shot("accounts-read-elsewhere")
    }

    // MARK: - Helpers of this class

    /// The number on the app's icon, as iOS says it of the icon ("2 new items"); none is 0.
    private func onIcon() -> Int? {
        let icon = springboard.icons["Smaltino"].firstMatch
        guard icon.exists else { return nil }
        let said = icon.value as? String ?? ""
        return Int(said.prefix(while: \.isNumber)) ?? 0
    }

    /// Pulls the notifications down from the top of the screen.
    private func pullDownNotifications() {
        springboard.coordinate(withNormalizedOffset: CGVector(dx: 0.25, dy: 0.005))
            .press(forDuration: 0.1, thenDragTo: springboard.coordinate(withNormalizedOffset: CGVector(dx: 0.25, dy: 0.7)))
    }

    /// Has the gateway tell the device how much is unread for `someone` and nothing more, as a
    /// homeserver does once they have read something elsewhere.
    private func sayUnread(_ count: Int, for someone: Someone, through gateway: String) async throws {
        let devices = try await someone.pushers().map { pusher in
            ["app_id": pusher["app_id"] ?? "", "pushkey": pusher["pushkey"] ?? "", "data": pusher["data"] ?? [:]]
        }
        // (The lab homeserver reaches the gateway at 127.0.0.2, this Mac at localhost: PushStatusTests.)
        let reached = gateway.replacingOccurrences(of: "//127.0.0.2:", with: "//localhost:")
        var request = URLRequest(url: URL(string: reached)!)
        request.httpMethod = "POST"
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        request.httpBody = try JSONSerialization.data(withJSONObject: ["notification": ["counts": ["unread": count], "devices": devices]])
        let (_, response) = try await URLSession.shared.data(for: request)
        XCTAssertEqual((response as? HTTPURLResponse)?.statusCode, 200, "the gateway")
    }

    /// Adds an account from the account's page, through the sign-in form.
    private func addAccount(_ lab: Lab, _ name: String, _ password: String) {
        openSettings("account")
        let add = element("add-account")
        reach(add, "the way to add an account")
        add.tap()
        signInOnTheForm(lab, name, password)
    }

    /// Fills in the sign-in form that is on screen, as `AppTest.signIn` does at the start of
    /// the app (the server is there already: the one signed in to last).
    private func signInOnTheForm(_ lab: Lab, _ name: String, _ password: String) {
        let server = app.textFields["server"]
        XCTAssertTrue(server.waitForExistence(timeout: 30), "the sign-in form")
        server.tap()
        server.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: 80) + lab.url)
        app.textFields["username"].tap()
        app.textFields["username"].typeText(name)
        app.secureTextFields["password"].tap()
        app.secureTextFields["password"].typeText(password)
        app.buttons["sign-in"].tap()
        XCTAssertTrue(app.textFields["server"].waitForNonExistence(timeout: 60), "the sign-in form, gone")
        notNowToSavingThePassword()
    }

    /// The reactions one touch away in what can be done with a message, as they stand now, in
    /// order (as QuickReactionTests reads them).
    private func quickOffered() -> [String] {
        app.buttons.matching(NSPredicate(format: "identifier BEGINSWITH 'react '")).allElementsBoundByIndex
            .map { String($0.identifier.dropFirst("react ".count)) }
    }

    /// Puts what can be done with a message away again, with a touch beside it.
    private func putActionsAway(_ action: XCUIElement) {
        for _ in 0..<3 where action.exists {
            app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.08)).tap()
            _ = action.waitForNonExistence(timeout: 5)
        }
        XCTAssertFalse(action.exists, "what can be done with the message, put away")
    }

    /// A reaction under a message, by what it reads, such as "👍 1".
    private func reactionUnder(_ label: String) -> XCUIElement {
        app.buttons.matching(NSPredicate(format: "identifier == 'reaction' AND label == %@", label)).firstMatch
    }

    /// Puts the account `userId` on screen from the account's page, and waits for `then`.
    private func switchAccount(to userId: String, until then: XCUIElement) {
        openSettings("account")
        let button = element("switch-account \(userId)")
        reach(button, "the way to \(userId)")
        tap(button, until: then, "switching to \(userId)")
    }

    /// Turns notifications on from the notice above the rooms; iOS asks whether the app may,
    /// the first time in a simulator. (In one that has just been made, iOS was seen to ask
    /// only half a minute later, while it was still setting itself up.)
    private func notifyFromTheNotice() {
        let turnOn = app.buttons["notice Turn on"]
        XCTAssertTrue(turnOn.waitForExistence(timeout: 60), "the notice that offers notifications")
        for _ in 0..<3 where turnOn.exists {
            notNowToSavingThePassword(seconds: 0)
            turnOn.tap()
            if turnOn.waitForNonExistence(timeout: 5) { break }
        }
        XCTAssertFalse(turnOn.exists, "the notice, once answered")
    }

    /// As `eventually`, answering iOS's question whether the app may notify whenever it is
    /// asked meanwhile (see `notifyFromTheNotice`).
    private func allowing(_ what: String, seconds: Double = 60, _ check: () async throws -> Bool) async throws {
        let allow = springboard.buttons["Allow"]
        let until = Date().addingTimeInterval(seconds)
        while Date() < until {
            if allow.exists { allow.tap() }
            if try await check() { return }
            notNowToSavingThePassword(seconds: 0)
            try await Task.sleep(for: .milliseconds(500))
        }
        XCTFail("not within \(Int(seconds)) s: \(what)")
    }

    /// Sends the app off the screen and gives it the moment its pause takes (as PushTests
    /// does): what comes now is announced by iOS, worded by the app's extension.
    private func leaveTheScreenForApple() async throws {
        XCUIDevice.shared.press(.home)
        let away = app.wait(for: .runningBackground, timeout: 30) || app.state == .runningBackgroundSuspended
        XCTAssertTrue(away, "the app, off the screen")
        try await Task.sleep(for: .seconds(3))
    }

    /// The keys of the pushers the homeserver has for `someone`.
    private func pushkeys(of someone: Someone) async throws -> [String] {
        try await someone.pushers().compactMap { $0["pushkey"] as? String }.sorted()
    }

    /// The tag of the account the app made `someone`'s pusher with (its data's `account`),
    /// where the homeserver has one pusher for them.
    private func pushTag(of someone: Someone) async throws -> String? {
        let pushers = try await someone.pushers()
        guard pushers.count == 1 else { return nil }
        return (pushers[0]["data"] as? [String: Any])?["account"] as? String
    }

    /// Has the homeserver of `someone` forget every pusher of theirs, from outside the app.
    private func forgetPushers(of someone: Someone) async throws {
        for pusher in try await someone.pushers() {
            guard let appId = pusher["app_id"] as? String, let pushkey = pusher["pushkey"] as? String else { continue }
            _ = try await someone.lab.call("POST", "/_matrix/client/v3/pushers/set",
                                           ["app_id": appId, "pushkey": pushkey, "kind": NSNull()], token: someone.token)
        }
        let left = try await pushkeys(of: someone)
        XCTAssertEqual(left, [], "the pushers of \(someone.userId), forgotten")
    }

    /// The account's devices, as the server lists them.
    private func deviceIds(of someone: Someone) async throws -> [String] {
        let answer = try await someone.lab.call("GET", "/_matrix/client/v3/devices", token: someone.token)
        return (answer["devices"] as? [[String: Any]] ?? []).compactMap { $0["device_id"] as? String }
    }

    /// A notification on the simulator's screen, outside the app, that says `words` as the
    /// account `userId`'s (under its title, with several accounts).
    private func notified(_ words: String, _ userId: String) -> XCUIElement {
        springboard.descendants(matching: .any)
            .matching(NSPredicate(format: "label CONTAINS[c] %@ AND label CONTAINS[c] %@", words, userId)).firstMatch
    }
}

/// Listens to a timeline and does nothing with it: the peer only writes.
private final class AccountsUnheard: TimelineListener, @unchecked Sendable {
    func onUpdate(items: [TimelineItem]) {}
}
