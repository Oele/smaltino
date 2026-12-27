import XCTest

/// Parental control: set up in the settings with a code and the rooms it allows; on, the
/// list holds only those, an invitation from anyone else does not show, the ways to new
/// conversations, searching messages, inviting and leaving are gone, and the account's
/// screen asks for the code. The right code opens it, where parental control is switched
/// off again. As Android's ParentalTest.
final class ParentalTests: RoomTest {
    /// Types `code` into the field for a code that the tests know as `id`.
    private func enter(_ code: String, in id: String) {
        let field = app.secureTextFields[id]
        XCTAssertTrue(field.waitForExistence(timeout: 30), "the field \(id)")
        enterWithKeyboard(code, in: field)
    }

    /// Something of the settings by the name the tests know it by, brought within reach,
    /// clear of the foot of the screen.
    private func reached(_ id: String) -> XCUIElement {
        let found = element(id)
        reach(found, "\(id), in the settings")
        clearOfTheFoot(found)
        return found
    }

    /// Turns parental control's switch over, clear of the foot of the screen, and waits
    /// until it shows so.
    private func flipParental() {
        let toggle = toggle("parental")
        clearOfTheFoot(toggle)
        let before = toggle.value as? String ?? ""
        toggle.coordinate(withNormalizedOffset: CGVector(dx: 0.92, dy: 0.5)).tap()
        let turned = XCTNSPredicateExpectation(predicate: NSPredicate(format: "value != %@", before), object: toggle)
        XCTAssertEqual(XCTWaiter().wait(for: [turned], timeout: 15), .completed, "the switch parental, turned")
    }

    func testParentalControlShowsOnlyWhatItAllows() async throws {
        let lab = try Lab()
        let run = Lab.run
        let kid = try await lab.register("kid\(run)", "kid-secret-1")
        let odd = try await lab.register("odd\(run)", "odd-secret-1", signedIn: true)
        let school = try await odd.createRoom(named: "Class \(run)", invite: [kid.userId])
        let elsewhere = try await odd.createRoom(named: "Elsewhere \(run)", invite: [kid.userId])
        let picture = try await odd.uploadMedia(pngOf(.systemGreen, width: 48, height: 48), mime: "image/png")
        try await odd.setState("m.room.image_pack", ["images": ["leaf": ["url": picture]]], in: school)
        try await odd.send("welcome to class", to: school)
        try await odd.send("welcome elsewhere", to: elsewhere)
        signIn(lab, "kid\(run)", "kid-secret-1")
        for (name, words) in [("Class \(run)", "welcome to class"), ("Elsewhere \(run)", "welcome elsewhere")] {
            accept(name, saying: words)
            back()
            XCTAssertTrue(app.buttons["room \(name)"].waitForExistence(timeout: 30), "\(name), joined, in the list")
        }
        let classRow = app.buttons["room Class \(run)"]
        let elsewhereRow = app.buttons["room Elsewhere \(run)"]
        let start = app.buttons["start"]
        XCTAssertTrue(start.exists, "the way to something new, without parental control")

        // The settings: the code in steps (two that differ lead back to the first), then on.
        openSettings("parental")
        // Off, it says what it would do once it is on.
        let means = reached("parental-means").label
        XCTAssertTrue(means.hasPrefix("When parental control is on"), "what it does, said for when it is on")
        // (Rooms are found by their name still: only what is said in them is not searched.)
        XCTAssertTrue(means.contains("searching messages are switched off"), means)
        reached("parental-setup").tap()
        enter("24680", in: "parental-new-code")
        XCTAssertTrue(showing("Step 1 of 2").exists, "the first step")
        app.buttons["parental-next"].tap()
        enter("13579", in: "parental-new-code-again")
        XCTAssertTrue(showing("Step 2 of 2").exists, "the second step")
        XCTAssertTrue(app.navigationBars["Confirm code"].exists, "the title, short enough to stand whole beside \"Back\"")
        shot("parental-code-again")
        app.buttons["parental-set-code"].tap()
        XCTAssertTrue(showing("The two codes are not the same. Choose one again.").waitForExistence(timeout: 10), "back at the first step, told why")
        enter("24680", in: "parental-new-code")
        app.buttons["parental-next"].tap()
        enter("24680", in: "parental-new-code-again")
        app.buttons["parental-set-code"].tap()
        XCTAssertTrue(element("parental-code-set").waitForExistence(timeout: 30), "the code set, clearly")
        shot("parental-code-set")
        app.buttons["parental-done"].tap()
        XCTAssertTrue(app.switches["parental"].waitForExistence(timeout: 15), "the switch, once there is a code")
        XCTAssertFalse(isOn(toggle("parental")), "off until switched on")
        flipParental()
        try await eventually("what it does, now that it is on") { self.reached("parental-means").label.hasPrefix("Parental control is on:") }
        XCTAssertTrue(showing("Only what is allowed is shown.").exists)

        // What is allowed, on a sheet of its own: found by name, ordered with what is allowed
        // first, and kept when saved.
        reached("parental-choose").tap()
        let allowClass = element("allow \(school)")
        let allowElsewhere = element("allow \(elsewhere)")
        XCTAssertTrue(allowClass.waitForExistence(timeout: 30), "the class listed")
        XCTAssertTrue(allowElsewhere.exists, "the other room listed")
        XCTAssertTrue(element("allow \(odd.userId)").waitForExistence(timeout: 30), "the people of the rooms listed")
        let find = element("parental-find")
        find.tap()
        find.typeText("class")
        XCTAssertTrue(allowElsewhere.waitForNonExistence(timeout: 10), "only the class found")
        XCTAssertFalse(allowClass.isSelected, "not allowed yet")
        allowClass.tap()
        chosen(allowClass, "the class ticked")
        find.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: 5))
        XCTAssertTrue(allowElsewhere.waitForExistence(timeout: 10), "everything listed again")
        // Or emptied by its cross, which keeps the keyboard.
        find.typeText("class")
        XCTAssertTrue(allowElsewhere.waitForNonExistence(timeout: 10), "only the class found again")
        let clear = app.buttons["parental-find-clear"]
        XCTAssertTrue(clear.exists, "the cross that empties the search")
        clear.tap()
        XCTAssertTrue(allowElsewhere.waitForExistence(timeout: 10), "everything listed again, from the cross")
        XCTAssertEqual(find.value(forKey: "hasKeyboardFocus") as? Bool, true, "the keyboard kept")
        // (The room in which something was said last is first, until what is allowed is.)
        try await odd.send("more elsewhere", to: elsewhere)
        try await eventually("the other room first, as the list has them") { allowElsewhere.frame.minY < allowClass.frame.minY }
        app.buttons["parental-order"].tap()
        let allowedFirst = app.buttons["parental-order-allowed_first"]
        XCTAssertTrue(allowedFirst.waitForExistence(timeout: 10), "the orders to choose from")
        allowedFirst.tap()
        try await eventually("what is allowed first") { allowClass.frame.minY < allowElsewhere.frame.minY }
        shot("parental-allowed")
        app.buttons["parental-save"].tap()
        XCTAssertTrue(allowClass.waitForNonExistence(timeout: 15), "the sheet closed")
        // (How much is allowed stands before the chevron of the row that leads there.)
        let counted = reached("parental-choose").label
        XCTAssertTrue(counted.hasSuffix("1 room, 0 people"), "what is allowed, counted: \(counted)")
        shot("parental-settings")
        closeAccount()

        // On: only the class; nothing new to start.
        XCTAssertTrue(elsewhereRow.waitForNonExistence(timeout: 30), "the other room, no longer listed")
        XCTAssertTrue(classRow.exists, "the class, listed")
        XCTAssertFalse(start.exists, "no way to something new")
        XCTAssertTrue(roomFilter("Unread").exists, "the other filters")
        XCTAssertFalse(roomFilter("Invitations").exists, "no filter for invitations, which are not shown")
        shot("parental-list")
        // The search finds conversations by name, only those allowed; no messages.
        app.buttons["search-open"].tap()
        let search = element("search")
        XCTAssertTrue(search.waitForExistence(timeout: 15), "the search")
        search.tap()
        search.typeText(run)
        XCTAssertTrue(element("chat Class \(run)").waitForExistence(timeout: 30), "the class by its name")
        XCTAssertFalse(element("chat Elsewhere \(run)").exists, "not the other room")
        XCTAssertFalse(element("search-tabs").exists, "no search of messages")
        shot("parental-search")
        back()
        XCTAssertTrue(classRow.waitForExistence(timeout: 15), "the room list")
        // An invitation from someone else does not show; it stands at the server all the same.
        let other = try await odd.createRoom(named: "Other \(run)", invite: [kid.userId])
        let invitation = app.buttons["accept Other \(run)"]
        XCTAssertFalse(element("section-Invites").waitForExistence(timeout: 6), "no invitations to expand")
        XCTAssertFalse(invitation.exists, "no invitation")
        // In the room that is allowed: no search of its messages; its info offers no
        // inviting, no settings, no exporting, no reporting and no leaving.
        touch(classRow, until: message("welcome to class"), "the class")
        XCTAssertTrue(app.buttons["room-title"].waitForExistence(timeout: 15), "the bar over the conversation")
        XCTAssertFalse(app.buttons["room-search"].exists, "no search in the room")
        shot("parental-room")
        // The class is allowed; a call to its teacher alone, in a conversation still to be made, is not.
        touchSender(of: "welcome to class")
        XCTAssertTrue(element("person-name").waitForExistence(timeout: 30), "the sender in the allowed room")
        XCTAssertFalse(element("person-voice-call").exists)
        XCTAssertFalse(element("person-video-call").exists)
        XCTAssertFalse(element("person-share").exists)
        XCTAssertFalse(element("person-copy-link").exists)
        element("person-close").tap()
        XCTAssertTrue(element("person-close").waitForNonExistence(timeout: 15), "the conversation again")
        touch(app.buttons["room-title"], until: element("people-row"), "the room's info")
        XCTAssertTrue(element("copy-link").waitForExistence(timeout: 15), "what the info still offers")
        app.swipeUp()
        app.swipeUp()
        for gone in ["invite", "room-settings", "room-roles", "export-room", "report-room", "leave-room"] {
            XCTAssertFalse(element(gone).exists, "\(gone) is not offered")
        }
        shot("parental-room-info")
        touch(element("packs-row"), until: element("pack-picture"), "the allowed room's picture")
        XCTAssertFalse(element("pack-save").exists, "no export while parental control holds")
        back()
        XCTAssertTrue(element("packs-row").waitForExistence(timeout: 15))
        back()
        back()
        XCTAssertTrue(classRow.waitForExistence(timeout: 15), "the room list again")

        // The settings ask for the code: a wrong one is refused, the right one opens it.
        app.buttons["account"].tap()
        XCTAssertTrue(app.secureTextFields["parental-code"].waitForExistence(timeout: 15), "the code asked for")
        XCTAssertFalse(element("settings-devices").exists || element("sign-out").exists, "no signing out without the code")
        enter("11111", in: "parental-code")
        shot("parental-code")
        app.buttons["parental-open"].tap()
        XCTAssertTrue(showing("that is not the code").waitForExistence(timeout: 10), "the wrong code refused")
        XCTAssertFalse(element("settings-devices").exists || element("sign-out").exists, "still shut")
        enter("24680", in: "parental-code")
        app.buttons["parental-open"].tap()
        XCTAssertTrue(element("settings-devices").waitForExistence(timeout: 15), "the settings, opened by the code")
        // Left without switching it off, it holds again.
        closeAccount()
        Thread.sleep(forTimeInterval: 2)
        XCTAssertFalse(elsewhereRow.exists, "still only what is allowed")
        XCTAssertFalse(start.exists, "still nothing new to start")
        app.buttons["account"].tap()
        XCTAssertTrue(app.secureTextFields["parental-code"].waitForExistence(timeout: 15), "the code asked for again")
        enter("24680", in: "parental-code")
        app.buttons["parental-open"].tap()
        XCTAssertTrue(element("settings-devices").waitForExistence(timeout: 15), "the settings, opened by the code")
        openSettings("parental")
        // Off again: everything is back, the invitation too.
        XCTAssertTrue(isOn(toggle("parental")), "on, as it was left")
        flipParental()
        closeAccount()
        XCTAssertTrue(elsewhereRow.waitForExistence(timeout: 30), "everything listed again")
        XCTAssertTrue(invitation.waitForExistence(timeout: 30), "the invitation shown")
        XCTAssertTrue(start.waitForExistence(timeout: 15), "something new to start again")
        let invited = try await odd.invited(in: other)
        XCTAssertEqual(invited, [kid.userId], "the invitation was never answered")
    }

    /// The switch is named for what it does, not for one of its states: never "on" while it
    /// is off. Off it says that everything is shown, on that only what is allowed is, in what
    /// VoiceOver hears (its label: its name, then what that means as it stands) and in its
    /// state (its value). In English, Dutch and Spanish, each chosen in the settings. As
    /// Android's.
    func testTheSwitchSaysWhatItDoesInEitherStateAndLanguage() async throws {
        let lab = try Lab()
        let run = Lab.run
        try await lab.register("kim\(run)", "kim-secret-1")
        signIn(lab, "kim\(run)", "kim-secret-1")
        openSettings("parental")
        reached("parental-setup").tap()
        enter("24680", in: "parental-new-code")
        app.buttons["parental-next"].tap()
        enter("24680", in: "parental-new-code-again")
        app.buttons["parental-set-code"].tap()
        XCTAssertTrue(element("parental-code-set").waitForExistence(timeout: 30), "the code set")
        app.buttons["parental-done"].tap()
        XCTAssertTrue(app.switches["parental"].waitForExistence(timeout: 15), "the switch, once there is a code")
        closeAccount()

        // Each language: its code, the switch's name, what it means off and on, and the words
        // that would say it is on.
        let languages: [(code: String, name: String, off: String, on: String, onWords: String)] = [
            ("en", "Use parental control", "Everything is shown.", "Only what is allowed is shown.", "Parental control on"),
            ("nl", "Ouderlijk toezicht gebruiken", "Alles is te zien.", "Alleen wat is toegestaan, is te zien.", "Ouderlijk toezicht aan"),
            ("es", "Usar el control parental", "Se muestra todo.", "Solo se muestra lo permitido.", "Control parental activado"),
        ]
        for language in languages {
            let what = language.code
            openSettings("language")
            let chip = element("language-\(what)")
            reach(chip, "\(what): the languages")
            chip.tap()
            openSettings("parental")
            let parental = toggle("parental")
            clearOfTheFoot(parental)
            try await eventually("\(what): the switch in its language") { parental.label.hasSuffix(language.off) }
            XCTAssertFalse(isOn(parental), "\(what): off")
            XCTAssertEqual(parental.label, "\(language.name), \(language.off)", "\(what): what it says off")
            XCTAssertFalse(parental.label.contains(language.onWords), "\(what): off, and said to be on: \(parental.label)")
            shot("parental-switch-off-\(what)")
            flipParental()
            XCTAssertTrue(isOn(parental), "\(what): on")
            XCTAssertEqual(parental.label, "\(language.name), \(language.on)", "\(what): what it says on")
            shot("parental-switch-on-\(what)")
            flipParental()
            XCTAssertFalse(isOn(parental), "\(what): off again")
            XCTAssertEqual(parental.label, "\(language.name), \(language.off)", "\(what): what it says off again")
            closeAccount()
        }
    }

    /// Parental control outlasts a new start of the app, which begins at the list of what
    /// is allowed, not in a conversation that was open before; and a person who is allowed
    /// brings the conversation of two with them.
    func testAnAllowedPersonAndANewStart() async throws {
        let lab = try Lab()
        let run = Lab.run
        let kid = try await lab.register("kit\(run)", "kit-secret-1", signedIn: true)
        let gran = try await lab.register("gran\(run)", "gran-secret-1", signedIn: true)
        let odd = try await lab.register("ole\(run)", "ole-secret-1", signedIn: true)
        // A conversation of two with gran, marked as one in the kid's account; and a room.
        let talk = try await gran.lab.call("POST", "/_matrix/client/v3/createRoom", [
            "preset": "trusted_private_chat", "is_direct": true, "invite": [kid.userId],
        ], token: gran.token)["room_id"] as! String
        let elsewhere = try await odd.createRoom(named: "Elsewhere \(run)", invite: [kid.userId])
        try await gran.send("hello from gran", to: talk)
        try await odd.send("welcome elsewhere", to: elsewhere)
        try await kid.join(talk)
        try await kid.join(elsewhere)
        _ = try await lab.call("PUT", "/_matrix/client/v3/user/\(kid.userId)/account_data/m.direct", [gran.userId: [talk]], token: kid.token)

        signIn(lab, "kit\(run)", "kit-secret-1")
        let talkRow = app.buttons["room gran\(run)"]
        let elsewhereRow = app.buttons["room Elsewhere \(run)"]
        XCTAssertTrue(talkRow.waitForExistence(timeout: 60), "the conversation with gran")
        XCTAssertTrue(elsewhereRow.waitForExistence(timeout: 60), "the room")

        openSettings("parental")
        reached("parental-setup").tap()
        enter("97531", in: "parental-new-code")
        app.buttons["parental-next"].tap()
        enter("97531", in: "parental-new-code-again")
        app.buttons["parental-set-code"].tap()
        XCTAssertTrue(app.buttons["parental-done"].waitForExistence(timeout: 30), "the code set")
        app.buttons["parental-done"].tap()
        // Gran is allowed, as a person; no room is.
        reached("parental-choose").tap()
        let allowGran = element("allow \(gran.userId)")
        XCTAssertTrue(allowGran.waitForExistence(timeout: 30), "gran, among the people")
        reach(allowGran, "gran, within reach")
        allowGran.tap()
        chosen(allowGran, "gran ticked")
        app.buttons["parental-save"].tap()
        XCTAssertTrue(allowGran.waitForNonExistence(timeout: 15), "the sheet closed")
        let counted = reached("parental-choose").label
        XCTAssertTrue(counted.hasSuffix("0 rooms, 1 person"), "what is allowed, counted: \(counted)")
        flipParental()
        closeAccount()
        XCTAssertTrue(elsewhereRow.waitForNonExistence(timeout: 30), "the room, no longer listed")
        XCTAssertTrue(talkRow.exists, "the conversation with someone allowed, listed")

        // A new start: still on, and only what is allowed.
        app.terminate()
        app.launchArguments = ["--mute"]
        app.launch()
        XCTAssertTrue(talkRow.waitForExistence(timeout: 60), "the conversation with gran, at a new start")
        XCTAssertFalse(elsewhereRow.exists, "the room, not listed at a new start")
        XCTAssertFalse(app.buttons["start"].exists, "nothing new to start")
        app.buttons["account"].tap()
        XCTAssertTrue(app.secureTextFields["parental-code"].waitForExistence(timeout: 15), "the code asked for at a new start")
    }
}
