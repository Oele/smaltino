import CoreLocation
import XCTest

/// Fields and searches (Fields.swift, design step 8a), as Android's FieldsTest has them: drawn
/// without a server (FieldsLab.swift, `--fields-lab`) in light, dark and black, a field that
/// is written in an outline of `Radius.xs` 46 high (a line of words with 12 around it), its
/// label above it where the outline begins, its supporting words, its error and its count
/// under it 12 in; its edge in the outline's colour, the primary while it has the keyboard
/// (and twice as wide), the error's where it is wrong. A search a capsule on a ground of its
/// own, 44 high (36 in a picker), a step higher while it has the keyboard, and a cross there
/// only while there are words, which empties it and keeps the keyboard up, touched beside its
/// drawing too.
///
/// And where they stand, each kept as a picture in light, dark and black (`step8a-…`): the
/// sign-in form, the search of everything, who ask to join refused with why, a room's people
/// searched, a place's words, the picker's emoji and GIFs searched, the recovery key and the
/// password to start over, and the lock's screen with a wrong code.
///
/// The choices (Choices.swift, design step 8b), as Android's FieldsTest has them: a chip of
/// every kind 32 high with a corner of 8, its words 16 in, touched over 44; chosen, on the
/// secondary container with no edge and no tick, and selected; else outlined in the
/// outline-variant on what it lies on. Drawn without a server (`--choices-lab`), and where
/// they stand (`step8b-…`): the spaces above the list, a new room's space, what is heard of
/// and the keywords, when pictures show, the language, the appearance and the size of text,
/// the search's tabs and filters (one chosen, a menu open), someone's role, and how long to
/// share a location, the last two segments of iOS's own.
final class FieldsLookTests: RoomTest {
    /// Every screen pictured is looked over for accessibility as well (Audit.swift).
    override var audited: Bool { true }

    /// Whether the fields' looks are asserted as well as noted (false only to take pictures
    /// of the look before them, on the code before it).
    private static let checked = true

    private static let looks = ["light", "dark", "black"]

    /// What a look found: asserted where the looks are checked, noted either way.
    private func holds(_ holds: Bool, _ what: String, file: StaticString = #filePath, line: UInt = #line) {
        if !holds { note("not so: \(what)") }
        if Self.checked { XCTAssertTrue(holds, what, file: file, line: line) }
    }

    // MARK: The lab

    func testFieldsAndSearchesAreOneOutlineAndOneCapsule() async throws {
        let base = app.launchArguments
        for look in Self.looks {
            app.launchArguments = base + ["--fields-lab", "-brightness", look]
            app.launch()
            let search = element("lab-search")
            XCTAssertTrue(search.waitForExistence(timeout: 30), "the fields, drawn")
            settle()
            shot("step8a-lab-\(look)")

            // A search: a capsule 44 high (36 in a picker) on surface-container-high (black's
            // own raised surface), no cross while it is empty.
            pill(search, high: 44, look, focused: false, "\(look): a search")
            pill(element("lab-search-compact"), high: 36, look, focused: false, "\(look): a search in a picker")
            holds(!app.buttons["lab-search-clear"].exists, "\(look): no cross in an empty search")

            // A field: an outline 46 high, its label above where the outline begins, its
            // supporting words under it, 12 in.
            let words = element("lab-words")
            if let box = outlined(words, look, "\(look): a field") {
                label(above: box, look, "\(look): a field's label")
                under(box, element("lab-words-supporting"), "\(look): a field's supporting words")
            }
            outlined(element("lab-password"), look, "\(look): a password")
            outlined(element("lab-code"), look, "\(look): a code")
            outlined(element("lab-lines"), look, "\(look): a field of several lines, on one")
            // The count, from 80% of the limit: at the end, under the field, heard in words.
            let count = element("field-count")
            holds(count.exists && count.label == "8 of 10 characters", "\(look): the count, heard as words, not \(count.exists ? count.label : "-")")
            if let box = outlined(element("lab-count"), look, "\(look): a field with a limit") {
                holds(count.frame.minY >= box.maxY - 1, "\(look): the count under the field")
                holds(abs(count.frame.maxX - (box.maxX - 12)) <= 2, "\(look): the count at its end, 12 in, at \(count.frame.maxX), not \(box.maxX - 12)")
            }

            // An error comes under its field, where the supporting words are, and the edge
            // is the error's.
            let wrong = element("lab-error")
            holds(!element("lab-error-words").exists, "\(look): no error yet")
            app.buttons["lab-wrong"].tap()
            let said = element("lab-error-words")
            XCTAssertTrue(said.waitForExistence(timeout: 10), "\(look): the field's error")
            settle()
            if let box = outlined(wrong, look, edge: .error, "\(look): a field in error") {
                under(box, said, "\(look): the field's error")
                label(above: box, look, tone: .error, "\(look): the label of a field in error")
            }
            shot("step8a-lab-error-\(look)")

            // With the keyboard: the edge in the primary, twice as wide, the label too.
            words.tap()
            settle()
            if let box = outlined(words, look, edge: .primary, "\(look): a field with the keyboard") {
                label(above: box, look, tone: .primary, "\(look): the label of a field with the keyboard")
            }
            shot("step8a-lab-focused-\(look)")
            // A code takes so many digits at most; a limit stops the typing.
            enterWithKeyboard("123456", in: element("lab-code"))
            holds(element("lab-code").value as? String == "1234", "\(look): a code of digits, four at most: \(element("lab-code").value ?? "-")")
            enterWithKeyboard("90", in: element("lab-count"))
            holds(element("lab-count").value as? String == "1234567890", "\(look): typing stops at the limit")
            holds(element("field-count").label == "10 of 10 characters", "\(look): counted at the limit")

            // The search with the keyboard: its ground a step higher; a cross with words, which
            // empties it and keeps the keyboard.
            try await crossEmpties(search, "lab-search", placeholder: "Search", look, high: 44)
            try await crossEmpties(element("lab-search-compact"), "lab-search-compact", placeholder: "Search emoji", look, high: 36)
            shot("step8a-lab-searched-\(look)")
            app.terminate()
        }
    }

    /// That the cross of the search `field` (`<id>-clear`) is there only while there are
    /// words, empties it, keeps the keyboard up, and is touched beside its drawing too.
    private func crossEmpties(_ field: XCUIElement, _ id: String, placeholder: String, _ look: String, high: CGFloat) async throws {
        let clear = app.buttons["\(id)-clear"]
        enterWithKeyboard("glaze", in: field)
        holds(clear.waitForExistence(timeout: 10), "\(look) \(id): the cross, with words")
        settle()
        pill(field, high: high, look, focused: true, "\(look) \(id): with the keyboard")
        guard clear.exists else { return }
        // In the capsule, at its end.
        holds(clear.frame.midY > field.frame.minY && clear.frame.midY < field.frame.maxY, "\(look) \(id): the cross beside the words")
        holds(clear.frame.minX >= field.frame.maxX - 1, "\(look) \(id): the cross after the words")
        clear.tap()
        holds(clear.waitForNonExistence(timeout: 10), "\(look) \(id): the cross gone with the words")
        let value = field.value as? String ?? ""
        holds(value.isEmpty || value == placeholder, "\(look) \(id): emptied, not \(value)")
        holds(field.value(forKey: "hasKeyboardFocus") as? Bool == true, "\(look) \(id): the keyboard kept")
        // Touched beside its drawing: emptied as well.
        field.typeText("kiln")
        holds(clear.waitForExistence(timeout: 10), "\(look) \(id): the cross again")
        guard clear.exists else { return }
        clear.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5)).withOffset(CGVector(dx: 0, dy: 14)).tap()
        holds(clear.waitForNonExistence(timeout: 10), "\(look) \(id): emptied from a touch under its cross")
    }

    func testChipsAreOneLookAndSegmentsTheSystems() async throws {
        let base = app.launchArguments
        for look in Self.looks {
            app.launchArguments = base + ["--choices-lab", "-brightness", look]
            app.launch()
            let all = app.buttons["lab-chip-all"]
            XCTAssertTrue(all.waitForExistence(timeout: 30), "the chips, drawn")
            settle()
            shot("step8b-lab-\(look)")

            // Two choices, one chosen: on the secondary container and selected, the other
            // outlined; 8 apart.
            let mentions = app.buttons["lab-chip-mentions"]
            chip(all, look, chosen: true, "\(look): a choice, chosen")
            chip(mentions, look, chosen: false, "\(look): a choice")
            holds(abs(mentions.frame.minX - all.frame.maxX - 8) <= 0.5, "\(look): two chips 8 apart, not \(mentions.frame.minX - all.frame.maxX)")
            // Touched over 44: 5 above its drawing, it is chosen.
            mentions.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0)).withOffset(CGVector(dx: 0, dy: -5)).tap()
            chosen(mentions, "\(look): a choice, touched above its drawing")
            settle()
            chip(mentions, look, chosen: true, "\(look): the other choice, chosen")
            chip(all, look, chosen: false, "\(look): the first choice, no longer")

            // A filter: a Down at its end; it opens its menu, and once it narrows down it is
            // chosen and says how.
            let filter = app.buttons["lab-filter"]
            chip(filter, look, chosen: false, "\(look): a filter")
            chip(app.buttons["lab-filter-chosen"], look, chosen: true, "\(look): a filter that narrows down")
            filter.tap()
            let week = app.buttons["lab-last-week"]
            XCTAssertTrue(week.waitForExistence(timeout: 10), "\(look): the filter's menu")
            settle()
            shot("step8b-lab-menu-\(look)")
            week.tap()
            XCTAssertTrue(week.waitForNonExistence(timeout: 10), "\(look): the menu, gone")
            chosen(filter, "\(look): the filter, narrowing down")
            holds(filter.label == "Last 7 days", "\(look): the filter says how, not \(filter.label)")
            settle()
            chip(filter, look, chosen: true, "\(look): the filter, chosen")

            // A keyword of one's own: outlined, a cross at its end, its name what a touch does,
            // which takes it out.
            let input = app.buttons["lab-input"]
            chip(input, look, chosen: false, "\(look): a keyword of one's own")
            holds(input.label == "Remove kiln", "\(look): a keyword's name, what a touch does: \(input.label)")
            // A suggestion and a chip that cannot be touched: outlined, never chosen.
            let suggestion = app.buttons["lab-suggestion"]
            chip(suggestion, look, chosen: false, "\(look): a suggestion")
            holds(!app.buttons["lab-chip-off"].isEnabled, "\(look): a chip that cannot be touched")
            holds(abs(app.buttons["lab-chip-off"].frame.height - 32) <= 0.5, "\(look): a chip that cannot be touched, 32 high")
            suggestion.tap()
            holds(element("lab-taken").label == "At the kiln", "\(look): the suggestion, taken: \(element("lab-taken").label)")
            holds(!suggestion.isSelected, "\(look): a suggestion, never chosen")
            input.tap()
            holds(input.waitForNonExistence(timeout: 10), "\(look): the keyword, taken out")

            // A segmented choice: iOS's own.
            let segments = app.segmentedControls["lab-segments"]
            holds(segments.exists && segments.buttons.count == 3, "\(look): three segments")
            app.terminate()
        }
    }

    // MARK: Where they stand

    /// The sign-in form, the search of everything, who ask to join refused with why, a room's
    /// people searched, a place's words, and the picker's emoji and GIFs searched.
    func testTheSignInFormTheSearchesAndTheFieldsOfARoom() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "fen\(run)"
        let fen = try await lab.register(me, "fen-secret-1", signedIn: true)
        let bo = try await lab.register("bo\(run)", "bo-secret-1", signedIn: true)
        let room = "Kiln talk \(run)"
        let roomId = try await fen.createRoom(named: room, invite: [])
        try await fen.setState("m.room.join_rules", ["join_rule": "knock"], in: roomId)
        _ = try await fen.send("the kiln is warm", to: roomId)
        try await bo.knock(on: roomId, saying: "I bring my own clay")
        XCUIDevice.shared.location = XCUILocation(location: CLLocation(latitude: 52.3702, longitude: 4.8952))
        let base = app.launchArguments
        for look in Self.looks {
            // (GIFs from a stand-in for Giphy: a build for the tests has no key.)
            app.launchArguments = base + ["--giphy-stand-in", "-brightness", look]
            app.launch()

            // The sign-in form: empty, then filled in, the password last.
            let server = app.textFields["server"]
            XCTAssertTrue(server.waitForExistence(timeout: 30), "\(look): the sign-in form")
            settle()
            shot("step8a-sign-in-\(look)")
            server.tap()
            server.typeText(lab.url)
            app.textFields["username"].tap()
            app.textFields["username"].typeText(me)
            let password = app.secureTextFields["password"]
            password.tap()
            password.typeText("fen-secret-1")
            settle()
            shot("step8a-sign-in-typed-\(look)")
            checkFormAction("sign-in", label: "Sign in", in: look)
            if let box = outlined(server, look, "\(look): the server") { label(above: box, look, "\(look): the server's label") }
            outlined(app.textFields["username"], look, "\(look): the username")
            if let box = outlined(password, look, edge: .primary, "\(look): the password, with the keyboard") {
                label(above: box, look, tone: .primary, "\(look): the password's label")
            }
            app.buttons["sign-in"].tap()
            if look != Self.looks.first { postponeConfirmation() }
            XCTAssertTrue(app.navigationBars.firstMatch.waitForExistence(timeout: 60), "\(look): the room list")
            notNowToSavingThePassword()

            // The search of everything: empty, typed, and emptied by its cross.
            tap(app.buttons["search-open"], until: element("search"), "\(look): the search")
            let search = element("search")
            settle()
            shot("step8a-search-\(look)")
            enterWithKeyboard("kiln", in: search)
            let clear = app.buttons["search-clear"]
            XCTAssertTrue(clear.waitForExistence(timeout: 10), "\(look): the cross that empties the search")
            settle()
            shot("step8a-search-typed-\(look)")
            pill(search, high: 44, look, focused: true, "\(look): the search")
            clear.tap()
            XCTAssertTrue(clear.waitForNonExistence(timeout: 10), "\(look): the search emptied")
            settle()
            shot("step8a-search-cleared-\(look)")
            holds(search.value(forKey: "hasKeyboardFocus") as? Bool == true, "\(look): the search keeps the keyboard")
            back()

            // Who ask to join, refused with why.
            let row = app.buttons["room \(room)"]
            XCTAssertTrue(row.waitForExistence(timeout: 60), "\(look): the room, in the list")
            tap(row, until: element("composer"), "\(look): the conversation")
            let view = app.buttons["join-requests-view"]
            XCTAssertTrue(view.waitForExistence(timeout: 60), "\(look): who ask, over the conversation")
            tap(view, until: app.navigationBars["Asking to join"], "\(look): who ask, and why")
            let refuse = app.buttons["refuse"].firstMatch
            XCTAssertTrue(refuse.waitForExistence(timeout: 30), "\(look): the way to refuse")
            settle()
            checkPrimaryLabel("let-in")
            refuse.tap()
            write("full until the spring", in: "refuse-why")
            settle()
            shot("step8a-refuse-why-\(look)")
            if let box = outlined(element("refuse-why"), look, edge: .primary, "\(look): why they are refused") {
                label(above: box, look, tone: .primary, "\(look): why they are refused, its label")
            }
            app.buttons["join-requests-close"].tap()
            XCTAssertTrue(app.navigationBars["Asking to join"].waitForNonExistence(timeout: 10), "\(look): who ask, put away")

            // The room's people, searched.
            touch(app.buttons["room-title"], until: element("people-row"), "\(look): the room's info")
            tap(element("people-row"), until: element("people-search"), "\(look): the room's people")
            write("fen", in: "people-search")
            settle()
            shot("step8a-people-search-\(look)")
            pill(element("people-search"), high: 44, look, focused: true, "\(look): the people's search")
            holds(app.buttons["people-search-clear"].exists, "\(look): the people's search has a cross")
            back()
            touch(app.navigationBars.buttons.element(boundBy: 0), until: element("composer"), "\(look): the conversation again")

            // A place's words.
            try await openMap(in: look)
            write("The kiln", in: "location-words")
            settle()
            shot("step8a-location-words-\(look)")
            if let box = outlined(element("location-words"), look, edge: .primary, "\(look): a place's words") {
                label(above: box, look, tone: .primary, "\(look): a place's words, their label")
            }
            app.navigationBars["Location"].buttons.firstMatch.tap()
            XCTAssertTrue(element("map").waitForNonExistence(timeout: 10), "\(look): the place's sheet, put away")

            // The picker under the box: its emoji and its GIFs, searched.
            tap(element("emoji-button"), until: element("tab-Emoji"), "\(look): the picker under the box")
            write("rocket", in: "emoji-search")
            XCTAssertTrue(app.buttons["rocket"].waitForExistence(timeout: 30), "\(look): the rocket, found")
            settle()
            shot("step8a-emoji-search-\(look)")
            pill(element("emoji-search"), high: 36, look, focused: true, "\(look): the emoji's search")
            holds(app.buttons["emoji-search-clear"].exists, "\(look): the emoji's search has a cross")
            element("tab-GIFs").tap()
            write("kiln", in: "gif-search")
            let found = app.buttons.matching(NSPredicate(format: "identifier == 'gif' AND label == 'Found kiln'")).firstMatch
            XCTAssertTrue(found.waitForExistence(timeout: 30), "\(look): a GIF, found")
            settle()
            shot("step8a-gif-search-\(look)")
            pill(element("gif-search"), high: 36, look, focused: true, "\(look): the GIFs' search")
            holds(app.buttons["gif-search-clear"].exists, "\(look): the GIFs' search has a cross")
            app.terminate()
        }
    }

    /// The recovery key, and the password to start over with a new identity: on a device of
    /// an account whose first device vouches for itself (one account for each look: starting
    /// over is begun, and left).
    func testTheRecoveryKeyAndThePasswordToStartOver() async throws {
        let lab = try Lab()
        let base = app.launchArguments
        for look in Self.looks {
            let name = "gus\(look.prefix(2))\(Lab.run)"
            try await lab.register(name, "gus-secret-1")
            let first = try await Peer.signIn(lab, name, "gus-secret-1")
            try await eventually("\(look): the first device to vouch for itself", seconds: 60) { first.security?.device == .verified }
            _ = try await first.client.newRecoveryKey()
            try await eventually("\(look): recovery to be set up") { first.security?.recovery == .enabled }

            app.launchArguments = base + ["-brightness", look]
            signIn(lab, name, "gus-secret-1", device: .later)
            let verify = element("notice Verify")
            XCTAssertTrue(verify.waitForExistence(timeout: 60), "\(look): word that this device is not verified")
            tap(verify, until: showing("This device is not verified yet."), "\(look): the security screen")
            // Starting over first, at the page's foot, while no keyboard covers it.
            let reset = element("reset-identity")
            reach(reset, "\(look): the way to start over")
            reset.tap()
            let start = app.alerts.buttons["reset-start"].firstMatch
            XCTAssertTrue(start.waitForExistence(timeout: 10), "\(look): starting over, asked in an alert")
            start.tap()
            let password = app.secureTextFields["reset-password"]
            XCTAssertTrue(password.waitForExistence(timeout: 30), "\(look): the password asked for")
            reach(password, "\(look): the password's field")
            password.tap()
            password.typeText("gus-secret-1")
            settle()
            shot("step8a-reset-password-\(look)")
            if let box = outlined(password, look, edge: .primary, "\(look): the password to start over") {
                label(above: box, look, tone: .primary, "\(look): the password's label")
            }
            checkFormAction("reset-confirm", label: "Continue", in: look)
            // Then the key, at the page's top again.
            let entry = element("recovery-key-entry")
            XCTAssertTrue(entry.waitForExistence(timeout: 30), "\(look): the field for the key")
            let window = app.windows.firstMatch
            for _ in 0..<6 where !(entry.isHittable && entry.frame.minY > 120) {
                window.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.25))
                    .press(forDuration: 0.05, thenDragTo: window.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.55)))
            }
            entry.tap()
            entry.typeText("EsTc 5oNy QEDE")
            settle()
            shot("step8a-recovery-key-\(look)")
            checkFormAction("verify-with-key", label: "Verify this device", in: look)
            if let box = outlined(entry, look, edge: .primary, "\(look): the recovery key") {
                label(above: box, look, tone: .primary, "\(look): the recovery key's label")
            }
            app.terminate()
        }
    }

    /// The lock's screen, after a wrong code: the field's own error, under it.
    func testTheLocksScreenWithAWrongCode() async throws {
        let lab = try Lab()
        let name = "lia\(Lab.run)"
        try await lab.register(name, "lia-secret-1")
        let lockArguments = ["--lock-away", "6", "--lock-wait", "300"]
        let base = app.launchArguments
        for look in Self.looks {
            app.launchArguments = base + ["-brightness", look] + lockArguments
            signIn(lab, name, "lia-secret-1", device: look == Self.looks.first ? .first : .later)
            openSettings("security")
            let lock = toggle("app-lock")
            clearOfTheFoot(lock)
            lock.coordinate(withNormalizedOffset: CGVector(dx: 0.92, dy: 0.5)).tap()
            enterWithKeyboard("1234", in: app.secureTextFields["lock-new-code"])
            app.buttons["lock-next"].tap()
            let again = app.secureTextFields["lock-new-code-again"]
            XCTAssertTrue(again.waitForExistence(timeout: 10), "\(look): the code asked again")
            enterWithKeyboard("1234", in: again)
            app.buttons["lock-next"].tap()
            let on = XCTNSPredicateExpectation(predicate: NSPredicate(format: "value == '1'"), object: lock)
            XCTAssertEqual(XCTWaiter().wait(for: [on], timeout: 15), .completed, "\(look): the lock on")
            closeAccount()
            app.terminate()

            app.launchArguments = ["--mute", "-brightness", look] + lockArguments
            app.launch()
            let code = app.secureTextFields["lock-code"]
            XCTAssertTrue(code.waitForExistence(timeout: 30), "\(look): the lock's screen")
            enterWithKeyboard("9999", in: code)
            let said = showing("That is not the code.")
            XCTAssertTrue(said.waitForExistence(timeout: 10), "\(look): a wrong code refused")
            settle()
            shot("step8a-lock-wrong-\(look)")
            // (In the error's colour, and two wide: the field keeps the keyboard.)
            if let box = outlined(code, look, edge: .error, focused: true, "\(look): the lock's code, wrong") {
                under(box, said, "\(look): the wrong code's error")
            }
            app.terminate()
        }
    }

    /// The choices where they stand, in each look: the spaces above the list, a new room's
    /// space, what is heard of and the keywords, when pictures show, the language, the
    /// appearance and the size of text, the search's tabs and filters (whose, chosen; a menu
    /// open), someone's role, and how long to share a location.
    func testTheChoicesWhereTheyStand() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "ivy\(run)"
        let ivy = try await lab.register(me, "ivy-secret-1", signedIn: true)
        let cy = try await lab.register("cy\(run)", "cy-secret-1", signedIn: true)
        let room = "Kiln talk \(run)"
        let roomId = try await ivy.createRoom(named: room, invite: [cy.userId])
        try await cy.join(roomId)
        _ = try await cy.send("the kiln is warm", to: roomId)
        _ = try await ivy.send("the kiln glaze is ready", to: roomId)
        let pottery = "Pottery \(run)"
        _ = try await ivy.createSpace(named: pottery, children: [roomId])
        let server = cy.userId.split(separator: ":", maxSplits: 1)[1]
        #if targetEnvironment(simulator)
        // Exercise the first-use prompts once. The later looks reuse those permissions.
        app.terminate()
        app.resetAuthorizationStatus(for: .photos)
        app.resetAuthorizationStatus(for: .location)
        #endif
        XCUIDevice.shared.location = XCUILocation(location: CLLocation(latitude: 52.3702, longitude: 4.8952))
        let base = app.launchArguments
        for look in Self.looks {
            app.launchArguments = base + ["-brightness", look]
            signIn(lab, me, "ivy-secret-1", device: look == Self.looks.first ? .first : .later)

            // The spaces above the list: all of them chosen, as the list comes.
            let all = app.buttons["space-all"]
            let space = app.buttons["space \(pottery)"]
            XCTAssertTrue(space.waitForExistence(timeout: 60), "\(look): the space above the list")
            // (iOS's offer to keep the password comes a while after the sign-in, over the list:
            // waited for here, where it came in four runs of five.)
            notNowToSavingThePassword(seconds: 10)
            clear()
            shot("step8b-spaces-\(look)")
            chip(all, look, chosen: true, "\(look): all the spaces")
            chip(space, look, chosen: false, "\(look): a space")
            holds(abs(space.frame.minX - all.frame.maxX - 8) <= 0.5, "\(look): the spaces 8 apart")

            // A new room's space: the system's picker, in the form.
            start("room")
            let inSpace = element("in-space")
            XCTAssertTrue(inSpace.waitForExistence(timeout: 30), "\(look): the space to put a room in")
            clear()
            shot("step8b-new-room-space-\(look)")
            app.buttons["cancel"].tap()
            XCTAssertTrue(inSpace.waitForNonExistence(timeout: 10), "\(look): the form, gone")

            // The settings' notifications: what is heard of, each a row of choices.
            openSettings("notifications")
            let heardAll = app.buttons["hearing-one-to-one-all"]
            let heardMentions = app.buttons["hearing-one-to-one-mentions"]
            reach(app.buttons["hearing-groups-mentions"], "\(look): what is heard of")
            clear()
            shot("step8b-hearing-\(look)")
            chip(heardAll, look, chosen: true, "\(look): all messages, in conversations of two")
            chip(heardMentions, look, chosen: false, "\(look): mentions and keywords, in conversations of two")
            holds(abs(heardMentions.frame.minX - heardAll.frame.maxX - 8) <= 0.5, "\(look): the hearing's chips 8 apart")
            // A keyword of one's own, taken out again.
            let entry = element("keyword-entry")
            reach(entry, "\(look): the box for a keyword")
            write("kiln", in: "keyword-entry")
            app.buttons["keyword-add"].tap()
            let keyword = element("keyword")
            XCTAssertTrue(keyword.waitForExistence(timeout: 30), "\(look): the keyword, listed")
            // (The keyboard put away, where the field still has it.)
            if entry.value(forKey: "hasKeyboardFocus") as? Bool == true { entry.typeText("\n") }
            clear()
            shot("step8b-keywords-\(look)")
            chip(keyword, look, chosen: false, "\(look): a keyword")
            holds(keyword.label == "Remove kiln", "\(look): a keyword's name, what a touch does: \(keyword.label)")
            keyword.tap()
            XCTAssertTrue(keyword.waitForNonExistence(timeout: 30), "\(look): the keyword, taken out")
            // When pictures show, the language, and how the app looks.
            openSettings("conversations")
            reach(app.segmentedControls["show-media"], "\(look): when pictures show")
            clear()
            shot("step8b-pictures-\(look)")
            openSettings("language")
            let device = app.buttons["language-device"]
            reach(app.buttons["language-nl"], "\(look): the languages")
            clear()
            shot("step8b-language-\(look)")
            chip(device, look, chosen: true, "\(look): the device's language")
            chip(app.buttons["language-nl"], look, chosen: false, "\(look): Dutch")
            openSettings("appearance")
            reach(app.segmentedControls["text-size"], "\(look): how the app looks")
            clear()
            shot("step8b-appearance-\(look)")
            closeAccount()

            // The conversation's search: its tabs, and its filters, whose chosen.
            tap(app.buttons["room \(room)"], until: element("composer"), "\(look): the conversation")
            tap(app.buttons["room-search"], until: element("search"), "\(look): the search of this conversation")
            enterWithKeyboard("kiln\n", in: element("search"))
            let from = element("search-from")
            XCTAssertTrue(from.waitForExistence(timeout: 30), "\(look): the search's filters")
            holds(app.segmentedControls["search-tabs"].exists, "\(look): the search's tabs, segments")
            chip(from, look, chosen: false, "\(look): from anyone")
            from.tap()
            write("@cy\(run):\(server)", in: "people")
            found("cy\(run)").tap()
            let fromCy = app.descendants(matching: .any).matching(NSPredicate(format: "identifier == 'search-from' AND label == %@", "From cy\(run)")).firstMatch
            XCTAssertTrue(fromCy.waitForExistence(timeout: 30), "\(look): the filter says whose")
            clear()
            shot("step8b-search-filters-\(look)")
            chip(fromCy, look, chosen: true, "\(look): from Cy")
            // A filter's menu, open: what kind, or when, where the search has them.
            let menu = [("search-kind", "search-kind-any"), ("search-when", "search-any-time")].first { element($0.0).exists }
            if let (filter, any) = menu {
                chip(element(filter), look, chosen: false, "\(look): \(filter)")
                tap(element(filter), until: app.buttons[any], "\(look): what \(filter) offers", timeout: 10)
                clear()
                shot("step8b-search-menu-\(look)")
                app.buttons[any].tap()
                XCTAssertTrue(app.buttons[any].waitForNonExistence(timeout: 10), "\(look): the menu, gone")
            } else {
                note("\(look): the search has no filter with a menu here")
            }
            back()
            XCTAssertTrue(element("composer").waitForExistence(timeout: 30), "\(look): the conversation again")

            // Someone's role: iOS's segments.
            touch(app.buttons["room-title"], until: element("people-row"), "\(look): the room's info")
            touch(element("people-row"), until: element("people-search"), "\(look): the room's people")
            touch(element("member cy\(run)"), until: element("person-name"), "\(look): Cy's page")
            let role = app.segmentedControls["role"]
            XCTAssertTrue(role.waitForExistence(timeout: 30), "\(look): the roles to give")
            clear()
            shot("step8b-role-\(look)")
            holds(role.buttons.count == 3 && role.buttons["Member"].isSelected, "\(look): three roles, a member's chosen")
            back()
            XCTAssertTrue(element("people-search").waitForExistence(timeout: 30), "\(look): the room's people again")
            touch(app.navigationBars.buttons.element(boundBy: 0), until: element("people-row"), "\(look): the room's info again")
            touch(app.navigationBars.buttons.element(boundBy: 0), until: element("composer"), "\(look): the conversation again")

            // How long to share a location: segments, as the role's.
            try await openMap(in: look)
            let lasting = app.segmentedControls["share-for"]
            reach(app.buttons["share-live"], "\(look): the way to share a location as it changes")
            holds(lasting.exists && lasting.buttons.count == 3, "\(look): how long, three segments")
            if lasting.exists {
                // (In the second look, iOS 27's segments in this sheet lifted their glass at
                // XCTest's quick touch and let it fall back where it was, on both servers, in
                // every run, as the runs' recordings show; in the first look the first touch
                // chose. Touched again, held a moment as a finger's touch is, three times at
                // most; how many it took is noted.)
                let hour = lasting.buttons["1 hour"]
                var touches = 0
                for _ in 0..<3 where !hour.isSelected {
                    if touches == 0 { hour.tap() } else { hour.press(forDuration: 0.3) }
                    touches += 1
                    let chosen = XCTNSPredicateExpectation(predicate: NSPredicate(format: "isSelected == true"), object: hour)
                    _ = XCTWaiter().wait(for: [chosen], timeout: 3)
                }
                note("\(look): an hour, chosen after \(touches) touches: \(hour.isSelected)")
                holds(hour.isSelected, "\(look): an hour, chosen")
            }
            clear()
            shot("step8b-share-for-\(look)")
            checkFormAction("send-my-location", label: "Send my location", in: look)
            app.terminate()
        }
    }

    // MARK: Measuring

    /// Measure only an active button whose whole frame is clear of the bars and keyboard.
    private func checkFormAction(_ id: String, label: String, in look: String) {
        guard auditing else { return }
        let matches = app.buttons.matching(identifier: id)
        let button = matches.element
        guard matches.count == 1, button.identifier == id, button.label == label, button.isEnabled else {
            XCTFail("\(look) expected one active \(label) button")
            return
        }
        // Keep the password picture as taken. Continue may still be under the keyboard's
        // glass, even when hittable. Scroll in the empty margin of the security page. A drag
        // can also put the keyboard away, which lets the page fall back and takes Continue
        // down near the foot again: draw it up again then, a few times at most.
        if id == "reset-confirm" {
            let window = app.windows.firstMatch
            for _ in 0..<3 where !AuditScene(app, XCUIScreen.main.screenshot()).inSight(button.frame) {
                window.coordinate(withNormalizedOffset: CGVector(dx: 0, dy: 0.34)).withOffset(CGVector(dx: 8, dy: 0))
                    .press(forDuration: 0.05,
                           thenDragTo: window.coordinate(withNormalizedOffset: CGVector(dx: 0, dy: 0.14)).withOffset(CGVector(dx: 8, dy: 0)),
                           withVelocity: .slow, thenHoldForDuration: 0.3)
                settle()
            }
        }
        let frame = button.frame
        let scene = AuditScene(app, XCUIScreen.main.screenshot())
        guard !frame.isEmpty, scene.inSight(frame), button.isHittable, button.isEnabled,
              button.label == label, button.frame == frame else {
            XCTFail("\(look) expected \(label) wholly in view at \(frame)")
            return
        }
        note("\(look): \(id) in view at \(frame)")
        checkPrimaryLabel(id, frame: frame, in: scene)
    }

    /// The theme's roles that a field is drawn in (Theme.swift): black keeps the dark ones.
    private enum Tone { case outline, primary, error, variant }

    private func colour(_ tone: Tone, _ look: String) -> Colour {
        let light = look == "light"
        switch tone {
        case .outline: return light ? Colour(red: 0x77, green: 0x77, blue: 0x77) : Colour(red: 0x91, green: 0x91, blue: 0x91)
        case .primary: return light ? Colour(red: 0x7E, green: 0x57, blue: 0x0F) : Colour(red: 0xF3, green: 0xBD, blue: 0x6E)
        case .error: return light ? Colour(red: 0xBA, green: 0x1A, blue: 0x1A) : Colour(red: 0xFF, green: 0xB4, blue: 0xAB)
        case .variant: return light ? Colour(red: 0x47, green: 0x47, blue: 0x47) : Colour(red: 0xC6, green: 0xC6, blue: 0xC6)
        }
    }

    /// A search's ground: surface-container-high, highest while it has the keyboard; in black
    /// its own raised surfaces (0x1A, 0x22).
    private func ground(_ look: String, focused: Bool) -> Colour {
        switch (look, focused) {
        case ("light", false): Colour(red: 0xE8, green: 0xE8, blue: 0xE8)
        case ("light", true): Colour(red: 0xE2, green: 0xE2, blue: 0xE2)
        case ("dark", false): Colour(red: 0x2A, green: 0x2A, blue: 0x2A)
        case ("dark", true): Colour(red: 0x35, green: 0x35, blue: 0x35)
        case (_, false): Colour(red: 0x1A, green: 0x1A, blue: 0x1A)
        default: Colour(red: 0x22, green: 0x22, blue: 0x22)
        }
    }

    /// The outline around the text field `field` (the element the tests know it by, inside
    /// it), found by its edge's colour (`edge`'s, within a picture's noise) outward from the
    /// field along its middle: it is noted, and that it is `high` high (46: a line of words
    /// with 12 above and under), its edge one point wide (two with the keyboard, `focused`:
    /// as the primary has it) and 12 from the words at the start, is held. Nil where none is
    /// found.
    @discardableResult
    private func outlined(_ field: XCUIElement, _ look: String, edge: Tone = .outline, focused: Bool? = nil, high: CGFloat = 46, _ what: String,
                          file: StaticString = #filePath, line: UInt = #line) -> CGRect? {
        guard there(field, what, file: file, line: line), let seen = Seen(app) else { return nil }
        let ink = colour(edge, look)
        let frame = field.frame
        let x = frame.minX + min(frame.width / 2, 40)
        guard let top = seen.run(from: CGPoint(x: x, y: frame.minY), by: CGVector(dx: 0, dy: -1), within: 24, ink),
              let bottom = seen.run(from: CGPoint(x: x, y: frame.maxY), by: CGVector(dx: 0, dy: 1), within: 24, ink),
              let start = seen.run(from: CGPoint(x: frame.minX, y: frame.midY), by: CGVector(dx: -1, dy: 0), within: 24, ink) else {
            note("\(what): no outline in \(edge) round \(frame)")
            holds(false, "\(what): an outline in its \(edge) colour", file: file, line: line)
            return nil
        }
        let box = CGRect(x: start.far, y: top.far, width: frame.maxX + (frame.minX - start.far) - start.far, height: bottom.far - top.far)
        note("\(what): outlined from \(box.minY) to \(box.maxY) (\(box.height) high), from \(box.minX), its edge \(top.width) wide; the words from \(frame.minX)")
        holds(abs(box.height - high) <= 1.5, "\(what): \(box.height) high, not \(high)", file: file, line: line)
        let wide: CGFloat = focused ?? (edge == .primary) ? 2 : 1
        holds(abs(top.width - wide) <= 0.5, "\(what): its edge \(top.width) wide, not \(wide)", file: file, line: line)
        holds(abs(frame.minX - box.minX - 12) <= 1.5, "\(what): its words \(frame.minX - box.minX) in, not 12", file: file, line: line)
        return box
    }

    /// That the label above the outline `box` begins where the outline does, in `tone`, and
    /// ends at most 8 points over it (its line's foot, `Space.xs` over the outline).
    private func label(above box: CGRect, _ look: String, tone: Tone = .variant, _ what: String,
                       file: StaticString = #filePath, line: UInt = #line) {
        guard let seen = Seen(app) else { return }
        let page = seen.at(box.minX + 2, box.minY - 26)
        var begins: CGFloat?
        var lowest: CGFloat?
        var inTone = false
        let ink = colour(tone, look)
        for y in stride(from: box.minY - 22, to: box.minY - 1.5, by: 1 / seen.scale) {
            for x in stride(from: box.minX - 4, to: box.minX + 80, by: 1 / seen.scale) {
                let here = seen.at(x, y)
                guard page.apart(here) > 90 else { continue }
                begins = min(begins ?? x, x)
                lowest = max(lowest ?? y, y)
                if ink.near(here) { inTone = true }
            }
        }
        note("\(what): ink from \(begins ?? -1), down to \(lowest ?? -1); the outline from \(box.minX), \(box.minY)")
        holds(abs((begins ?? -100) - box.minX) <= 2, "\(what): begins at \(begins ?? -1), where the outline does (\(box.minX))", file: file, line: line)
        holds((lowest ?? -100) >= box.minY - 8, "\(what): just above the outline, its ink down to \(lowest ?? -1)", file: file, line: line)
        holds(inTone, "\(what): in its colour (\(tone))", file: file, line: line)
    }

    /// That `said` (a field's supporting words or error) stands under the outline `box`, 4
    /// under it and 12 in, where the words in the field begin.
    private func under(_ box: CGRect, _ said: XCUIElement, _ what: String, file: StaticString = #filePath, line: UInt = #line) {
        guard there(said, what, file: file, line: line) else { return }
        let frame = said.frame
        note("\(what): from \(frame.minX), \(frame.minY); the outline to \(box.maxY), from \(box.minX)")
        holds(frame.minY >= box.maxY - 0.5 && frame.minY <= box.maxY + 6, "\(what): just under the field, at \(frame.minY), the field to \(box.maxY)", file: file, line: line)
        holds(abs(frame.minX - (box.minX + 12)) <= 2, "\(what): 12 in, at \(frame.minX), not \(box.minX + 12)", file: file, line: line)
    }

    /// That the search `field` stands in a capsule `high` high on its ground (a step higher
    /// while `focused`), looked at between its magnifier and its words.
    private func pill(_ field: XCUIElement, high: CGFloat, _ look: String, focused: Bool, _ what: String,
                      file: StaticString = #filePath, line: UInt = #line) {
        guard there(field, what, file: file, line: line), let seen = Seen(app) else { return }
        let frame = field.frame
        let x = frame.minX - 3
        let want = ground(look, focused: focused)
        let here = seen.at(x, frame.midY)
        note("\(what): its ground \(here.red),\(here.green),\(here.blue) at \(x)")
        holds(want.apart(here) <= 9, "\(what): on \(want.red),\(want.green),\(want.blue), not \(here.red),\(here.green),\(here.blue)", file: file, line: line)
        // (How high: as far as the ground reaches above and under the middle.)
        var top = frame.midY
        while top > frame.midY - 40 && seen.at(x, top - 1 / seen.scale).apart(here) <= 6 { top -= 1 / seen.scale }
        var bottom = frame.midY
        while bottom < frame.midY + 40 && seen.at(x, bottom + 1 / seen.scale).apart(here) <= 6 { bottom += 1 / seen.scale }
        let height = bottom - top + 1 / seen.scale
        note("\(what): \(height) high, from \(top)")
        holds(abs(height - high) <= 1.5, "\(what): \(height) high, not \(high)", file: file, line: line)
    }
    /// A chosen chip's ground: the secondary container (black keeps the dark one).
    private func chipGround(_ look: String) -> Colour {
        look == "light" ? Colour(red: 0xFA, green: 0xDE, blue: 0xBC) : Colour(red: 0x56, green: 0x44, blue: 0x2A)
    }

    /// The edge round a chip that is not chosen: the outline-variant.
    private func chipEdge(_ look: String) -> Colour {
        look == "light" ? Colour(red: 0xC6, green: 0xC6, blue: 0xC6) : Colour(red: 0x47, green: 0x47, blue: 0x47)
    }

    /// That `chip` is drawn 32 high with a corner of 8 (not round), its words from 16 in;
    /// `chosen`, selected, on the secondary container with no edge; else not selected, on what
    /// it lies on (as beside it), in an edge of one point in the outline-variant.
    private func chip(_ chip: XCUIElement, _ look: String, chosen: Bool, _ what: String,
                      file: StaticString = #filePath, line: UInt = #line) {
        guard there(chip, what, file: file, line: line) else { return }
        // (Never under iOS's offer to keep the password, which dims the whole screen.)
        notNowToSavingThePassword(seconds: 0)
        guard let seen = Seen(app) else { return }
        let frame = chip.frame
        let beside = seen.at(frame.minX - 3, frame.midY)
        let inside = seen.at(frame.minX + 6, frame.midY)
        note("\(what): \(frame), on \(inside.red),\(inside.green),\(inside.blue), beside it \(beside.red),\(beside.green),\(beside.blue)")
        holds(abs(frame.height - 32) <= 0.5, "\(what): \(frame.height) high, not 32", file: file, line: line)
        holds(chip.isSelected == chosen, "\(what): \(chosen ? "selected" : "not selected")", file: file, line: line)
        let ground = chosen ? chipGround(look) : beside
        if chosen {
            holds(ground.apart(inside) <= 9, "\(what): on the secondary container, not \(inside.red),\(inside.green),\(inside.blue)", file: file, line: line)
            // (No edge: its ground to its very side.)
            let side = seen.at(frame.minX + 0.5, frame.midY)
            holds(ground.apart(side) <= 15, "\(what): no edge, its ground to its side, not \(side.red),\(side.green),\(side.blue)", file: file, line: line)
            // A corner of 8: filled 2.5 in at 4 down, where a capsule's would begin 5.4 in;
            // and rounded, not square.
            let corner = seen.at(frame.minX + 2.5, frame.minY + 4)
            holds(ground.apart(corner) <= 15, "\(what): a corner of 8, not round", file: file, line: line)
            holds(beside.apart(seen.at(frame.minX + 0.4, frame.minY + 0.4)) <= 24, "\(what): its corner rounded", file: file, line: line)
        } else {
            holds(beside.apart(inside) <= 9, "\(what): no ground of its own, on \(inside.red),\(inside.green),\(inside.blue)", file: file, line: line)
            let edge = seen.run(from: CGPoint(x: frame.minX - 2, y: frame.midY), by: CGVector(dx: 1, dy: 0), within: 6, chipEdge(look))
            note("\(what): its edge from \(edge?.near ?? -1), \(edge?.width ?? -1) wide")
            holds(edge.map { abs($0.width - 1) <= 0.5 } == true, "\(what): an edge of one point in the outline-variant", file: file, line: line)
            // A corner of 8: its edge 1-2 in at 4 down (a capsule's 5.4 in).
            let corner = seen.run(from: CGPoint(x: frame.minX - 1, y: frame.minY + 4), by: CGVector(dx: 1, dy: 0), within: 4, chipEdge(look))
            holds(corner != nil, "\(what): a corner of 8, not round", file: file, line: line)
        }
        // Its words from 16 in: the first ink after its start, about its middle.
        var words: CGFloat?
        for y in stride(from: frame.midY - 4, through: frame.midY + 4, by: 1 / seen.scale) {
            for x in stride(from: frame.minX + 3, to: frame.minX + 30, by: 1 / seen.scale) where seen.at(x, y).apart(ground) > 90 {
                words = min(words ?? x, x)
                break
            }
        }
        note("\(what): its words from \(words.map { $0 - frame.minX } ?? -1) in")
        holds(words.map { $0 - frame.minX >= 15 && $0 - frame.minX <= 19 } == true,
              "\(what): its words 16 in, not \(words.map { $0 - frame.minX } ?? -1)", file: file, line: line)
    }

    /// The attachment panel may ask for Photos while Location asks where the device is.
    /// Answer whichever SpringBoard is showing, including a prompt that appears after the map.
    private func openMap(in look: String) async throws {
        let location = element("attach-location")
        let map = element("map")
        let springboard = XCUIApplication(bundleIdentifier: "com.apple.springboard")
        var permissions = [springboard.buttons["Allow While Using App"]]
        #if targetEnvironment(simulator)
        // Restore the simulator's normal full Photos access for the tests that follow.
        permissions.append(springboard.buttons.matching(identifier: "kTCCServicePhotos-allow-button").element(boundBy: 0))
        #endif

        func answerPermission() -> Bool {
            guard let button = permissions.first(where: { $0.exists && $0.isHittable }) else { return false }
            button.tap()
            return true
        }

        tap(element("attach"), until: location, "\(look): what can be attached")
        try await eventually("\(look): the map", seconds: 30) {
            if answerPermission() { return false }
            if map.exists { return true }
            if location.isHittable { location.tap() }
            return false
        }
        // Once the device is found the progress line disappears and the controls stop moving.
        try await eventually("\(look): the map, where the device is", seconds: 60) {
            if answerPermission() { return false }
            return map.value as? String == "52.37020° N, 4.89520° E"
        }
    }

    /// The screen as it stands, to be looked at: iOS's offer to keep the password answered
    /// where it stands over the app (it comes when it likes after a sign-in and dims the whole
    /// screen, which every colour measured then takes on: FADEBC as 200,178,150), and what moves
    /// settled.
    private func clear() {
        notNowToSavingThePassword(seconds: 0)
        settle()
    }

    private func start(_ kind: String) {
        let plus = app.buttons["start"]
        XCTAssertTrue(plus.waitForExistence(timeout: 30), "the + over the rooms")
        let choice = app.buttons["start-\(kind)"]
        tap(plus, until: choice, "what the + starts")
        choice.tap()
    }
}

/// A picture of the screen, looked at point by point.
private struct Seen {
    let scale: CGFloat
    private let width: Int
    private let height: Int
    private let bytes: [UInt8]

    @MainActor init?(_ app: XCUIApplication) {
        guard let image = XCUIScreen.main.screenshot().image.cgImage else { return nil }
        let (wide, high) = (image.width, image.height)
        var bytes = [UInt8](repeating: 0, count: wide * high * 4)
        let drawn = bytes.withUnsafeMutableBytes { buffer -> Bool in
            guard let context = CGContext(data: buffer.baseAddress, width: wide, height: high, bitsPerComponent: 8,
                                          bytesPerRow: wide * 4, space: CGColorSpace(name: CGColorSpace.sRGB)!,
                                          bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else { return false }
            context.draw(image, in: CGRect(x: 0, y: 0, width: wide, height: high))
            return true
        }
        guard drawn else { return nil }
        width = wide
        height = high
        scale = CGFloat(wide) / app.windows.firstMatch.frame.width
        self.bytes = bytes
    }

    /// The colour at a point, in points.
    func at(_ x: CGFloat, _ y: CGFloat) -> Colour {
        let column = min(max(Int(x * scale), 0), width - 1)
        let row = min(max(Int(y * scale), 0), height - 1)
        let index = (row * width + column) * 4
        return Colour(red: Int(bytes[index]), green: Int(bytes[index + 1]), blue: Int(bytes[index + 2]))
    }

    /// Going from `start` a pixel at a time the way `by` says, for `within` points: where a
    /// run of `colour` (near it) begins, how wide it is, and where it ends (`far`, the side
    /// away from `start`, the outer edge of what it found). Nil where there is none.
    func run(from start: CGPoint, by: CGVector, within: CGFloat, _ colour: Colour) -> (near: CGFloat, far: CGFloat, width: CGFloat)? {
        let step = 1 / scale
        var found: CGFloat?
        var distance: CGFloat = step
        while distance <= within {
            let here = at(start.x + by.dx * distance, start.y + by.dy * distance)
            if colour.near(here) {
                if found == nil { found = distance }
            } else if let begun = found {
                let along = { (d: CGFloat) in by.dx != 0 ? start.x + by.dx * d : start.y + by.dy * d }
                // (The far side: the pixel after the last of the run, as a frame's edge.)
                let far = by.dx + by.dy < 0 ? along(distance) + step : along(distance)
                return (along(begun), far, distance - begun)
            }
            distance += step
        }
        return nil
    }
}

private extension Colour {
    /// How far apart two colours are: the sum of their channels' differences.
    func apart(_ other: Colour) -> Int {
        abs(red - other.red) + abs(green - other.green) + abs(blue - other.blue)
    }
}

private extension Someone {
    /// Asks to join a room, with why.
    func knock(on roomId: String, saying reason: String) async throws {
        let room = roomId.addingPercentEncoding(withAllowedCharacters: .alphanumerics)!
        _ = try await lab.call("POST", "/_matrix/client/v3/knock/\(room)", ["reason": reason], token: token)
    }
}
