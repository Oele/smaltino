import XCTest

/// A room's info: what it is and who is in it, its link, inviting someone, and leaving it;
/// changing what it is called, what it is about and its picture; how much is heard of it;
/// reporting it; and, on a page behind it, how it is run.
final class RoomInfoTests: RoomTest {
    func testTheRoomsPeopleItsLinkInvitingAndLeaving() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "pia\(run)"
        try await lab.register(me, "pia-secret-1")
        let quin = try await lab.register("quin\(run)", "quin-secret-1", signedIn: true)
        try await lab.register("rex\(run)", "rex-secret-1")
        let (myId, rexId) = ("@\(me):\(quin.server)", "@rex\(run):\(quin.server)")
        let room = "Glaze club \(run)"
        let roomId = try await quin.createRoom(named: room, invite: [myId], topic: "What came out of the kiln",
                                               anyoneInvites: true)
        // An address it goes by, and a message pinned.
        let address = try await quin.setAddress("glaze\(run)", of: roomId)
        let welcome = try await quin.send("welcome", to: roomId)
        try await quin.setState("m.room.pinned_events", ["pinned": [welcome]], in: roomId)

        signIn(lab, me, "pia-secret-1")
        accept(room, saying: "welcome")

        // The room's name over the conversation is one button to its info, with its picture and the line under it; there is no "i" beside it. Its
        // people are a row there: back from them leads to the info, and from that to the
        // conversation.
        let title = app.buttons["room-title"]
        XCTAssertTrue(title.waitForExistence(timeout: 30), "the room's name, a button")
        XCTAssertTrue(title.label.contains(room), "called by the room's name: \(title.label)")
        try await eventually("the line under the name, in the same button") { title.label.contains("2 people") }
        XCTAssertEqual(app.descendants(matching: .any).matching(identifier: "room-title").count, 1,
                       "the picture, the name and the line under it, one element")
        XCTAssertFalse(app.buttons["room-info"].exists, "no \"i\" in the bar")
        touch(title, until: element("people-row"), "the room's info, from its name")
        touch(element("people-row"), until: element("people-search"), "the room's people, from its info")
        XCTAssertTrue(showing("Admins (1)").waitForExistence(timeout: 30), "who runs the room")
        back()
        XCTAssertTrue(element("people-row").waitForExistence(timeout: 30), "the room's info again")
        back()
        XCTAssertTrue(element("composer").waitForExistence(timeout: 30), "the conversation again")

        // Its info: what it is, and the way to who is in it. (The room's picture, at the start
        // of the same button, leads there as well.)
        XCTAssertTrue(title.waitForExistence(timeout: 30), "the room's name and picture again")
        let picture = title.coordinate(withNormalizedOffset: CGVector(dx: 0, dy: 0.5)).withOffset(CGVector(dx: 16, dy: 0))
        for _ in 0..<3 where !element("people-row").exists {
            picture.tap()
            _ = element("people-row").waitForExistence(timeout: 8)
        }
        XCTAssertTrue(element("people-row").waitForExistence(timeout: 60), "the room's info, from its picture")
        XCTAssertTrue(showing("What came out of the kiln").waitForExistence(timeout: 30), "its topic")
        XCTAssertTrue(showing("People (2)").waitForExistence(timeout: 30), "two people")
        // Under its name the address it goes by, as Element X has it, and under that its topic;
        // what kind of room it is, in marks; and the way to what is pinned, how many at the
        // row's end.
        let shownAddress = element("info-address")
        XCTAssertTrue(shownAddress.waitForExistence(timeout: 30), "the room's address")
        XCTAssertEqual(shownAddress.label, address)
        // (By their middles: text that can be selected is given a larger frame than its words.)
        XCTAssertLessThan(element("room-name").frame.midY, shownAddress.frame.midY, "the address under the name")
        XCTAssertLessThan(shownAddress.frame.midY, element("room-topic").frame.midY, "the topic under the address")
        XCTAssertTrue(element("mark-not-encrypted").exists, "the mark that it is not encrypted")
        XCTAssertFalse(element("mark-public").exists, "no mark of a public room: only who is invited joins")
        let pinnedRow = element("pinned-row")
        XCTAssertTrue(pinnedRow.waitForExistence(timeout: 30), "the way to what is pinned")
        XCTAssertTrue(pinnedRow.label.contains("1"), "how many, before the chevron: \(pinnedRow.label)")
        // (Nothing to change for someone who does not run the room.)
        XCTAssertFalse(element("edit-room").exists, "no editing for a member")
        XCTAssertFalse(element("change-picture").exists, "no new picture from a member")
        shot("room-info")

        // Its link, for someone else.
        app.buttons["copy-link"].tap()
        XCTAssertTrue(showing("Link copied.").waitForExistence(timeout: 30), "word that the link was copied")

        // Its people, on a page of their own behind the info: in groups.
        touch(element("people-row"), until: element("people-search"), "the room's people")
        XCTAssertTrue(showing("Admins (1)").waitForExistence(timeout: 30), "the one who runs the room")
        XCTAssertTrue(showing("Members (1)").exists, "and the one who does not")
        XCTAssertTrue(element("member \(me)").label.contains("You"), "which of them the user is")
        shot("people")

        // Found by name among the people, whatever the case.
        write("QUIN", in: "people-search")
        XCTAssertTrue(element("member \(me)").waitForNonExistence(timeout: 30), "only who fits the name")
        XCTAssertTrue(element("member quin\(run)").exists, "Quin, found")
        element("people-search").typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: 4))
        XCTAssertTrue(element("member \(me)").waitForExistence(timeout: 30), "everyone again")
        element("people-search").typeText("nobody at all")
        XCTAssertTrue(showing("Nobody here by that name.").waitForExistence(timeout: 30), "word that nobody fits")
        // Its cross empties it and keeps the keyboard: everyone again.
        let clear = app.buttons["people-search-clear"]
        XCTAssertTrue(clear.exists, "the cross that empties the search")
        clear.tap()
        XCTAssertTrue(element("member \(me)").waitForExistence(timeout: 30), "everyone again, from the cross")
        XCTAssertFalse(clear.exists, "no cross while the search is empty")
        XCTAssertEqual(element("people-search").value(forKey: "hasKeyboardFocus") as? Bool, true, "the keyboard kept")
        back()
        XCTAssertTrue(element("people-row").waitForExistence(timeout: 30), "the info again, behind the people")

        // Someone invited from here: found, invited, and then among the people as invited.
        app.buttons["invite"].tap()
        write(rexId, in: "people")
        touch(found("rex\(run)"), until: showing("Invited rex\(run)."), "word that Rex was invited")
        try await eventually("Rex is invited, as the server has it") { try await quin.invited(in: roomId) == [rexId] }
        XCTAssertTrue(showing("People (3)").waitForExistence(timeout: 30), "three people now")
        touch(element("people-row"), until: showing("Invited (1)"), "Rex among the people, invited")
        back()

        // What is pinned, from its row: the conversation again, the list of them over it, as
        // from the bar over the conversation.
        XCTAssertTrue(pinnedRow.waitForExistence(timeout: 30), "the info again, with the way to what is pinned")
        touch(pinnedRow, until: element("pinned-message"), "the pinned messages, from the info")
        XCTAssertTrue(element("pinned-message").label.contains("welcome"), element("pinned-message").label)
        XCTAssertFalse(element("people-row").exists, "the info gone")
        touch(element("pinned-close"), until: element("composer"), "the conversation, the list put away")
        XCTAssertTrue(element("pinned-message").waitForNonExistence(timeout: 30), "the list gone")
        touch(title, until: element("people-row"), "the room's info again")

        // What it takes to do each thing is there to look at, and none of it to change.
        reach(element("room-roles"), "the way to the room's roles")
        touch(element("room-roles"), until: element("level-invite"), "the room's roles, to look at")
        reach(element("levels-advanced"), "the roles apart")
        touch(element("levels-advanced"), until: element("level-name"), "the roles for its name, topic and picture")
        for name in ["describe", "name", "topic", "avatar"] {
            XCTAssertFalse(element("level-\(name)").isEnabled, "\(name), not to change")
        }
        app.swipeUp()
        XCTAssertFalse(element("reset-levels").exists, "no reset")
        back()

        // Leaving: asked first; then the room is gone from the list, and Quin is alone in it.
        XCTAssertTrue(element("room-roles").waitForExistence(timeout: 30), "the info again")
        reach(app.buttons["leave-room"], "the way out of the room")
        let leave = app.alerts.buttons["Leave"]
        touch(app.buttons["leave-room"], until: leave, "the question before leaving")
        leave.tap()
        XCTAssertTrue(app.buttons["start"].waitForExistence(timeout: 30), "the room list again")
        XCTAssertTrue(app.buttons["room \(room)"].waitForNonExistence(timeout: 30), "the room, gone from the list")
        try await eventually("only Quin is in the room") { try await quin.joined(in: roomId) == [quin.userId] }

        // Asked back at once: an invitation again, not the room as joined, though it was
        // joined on this device a while before; accepted, the conversation is there again.
        try await quin.invite(myId, to: roomId)
        accept(room, saying: "welcome")
        try await eventually("Pia in the room again, as the server has it") { try await quin.joined(in: roomId).count == 2 }
    }

    /// Who runs a room changes what it is called and what it is about, gives it a picture
    /// (which a touch shows by itself), says how much to hear of it, and reports it.
    func testChangingARoomHearingLessOfItAndReportingIt() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "una\(run)"
        try await lab.register(me, "una-secret-1")
        // One more device of the user's, to see what the account keeps at the server.
        let mine = try await lab.login(me, "una-secret-1")
        let vik = try await lab.register("vik\(run)", "vik-secret-1", signedIn: true)
        let room = "Kiln crew \(run)"
        let roomId = try await vik.createRoom(named: room, invite: [mine.userId])
        try await vik.promote(mine.userId, in: roomId)
        try await vik.send("welcome", to: roomId)

        signIn(lab, me, "una-secret-1")
        accept(room, saying: "welcome")
        touch(app.buttons["room-title"], until: element("edit-room"), "the room's info, with the way to change it")

        // Its name and what it is about: only what changed is sent.
        element("edit-room").tap()
        let name = element("edit-name")
        XCTAssertTrue(name.waitForExistence(timeout: 30), "the field for the name")
        XCTAssertEqual(name.value as? String, room, "the name as it is")
        // (Touched at its end, to write on from there.)
        name.coordinate(withNormalizedOffset: CGVector(dx: 0.95, dy: 0.5)).tap()
        name.typeText(" two")
        write("Who fires when", in: "edit-topic")
        shot("edit-room")
        element("edit-save").tap()
        try await eventually("the new name, at Vik") {
            try await vik.state("m.room.name", in: roomId)?["name"] as? String == "\(room) two"
        }
        try await eventually("the topic, at Vik") {
            try await vik.state("m.room.topic", in: roomId)?["topic"] as? String == "Who fires when"
        }
        XCTAssertTrue(showing("Who fires when").waitForExistence(timeout: 30), "the topic, here")
        XCTAssertTrue(showing("\(room) two").waitForExistence(timeout: 30), "the new name, here")

        // A picture for the room, from the library: our photo, the newest there.
        element("change-picture").tap()
        let photo = app.images.matching(identifier: "PXGGridLayout-Info").firstMatch
        XCTAssertTrue(photo.waitForExistence(timeout: 30), "a photo in the picker")
        photo.tap()
        try await eventually("the room's picture, at Vik", seconds: 60) {
            (try await vik.state("m.room.avatar", in: roomId)?["url"] as? String)?.hasPrefix("mxc://") == true
        }
        // A touch on it shows it by itself, whole; and back.
        let picture = element("own-picture")
        XCTAssertTrue(picture.waitForExistence(timeout: 30), "the room's picture, to touch")
        touch(picture, until: element("picture-alone"), "the picture by itself")
        try await Task.sleep(for: .seconds(2))
        shot("room-picture")
        element("picture-close").tap()
        XCTAssertTrue(element("picture-alone").waitForNonExistence(timeout: 15), "the info again")

        // How much is heard of it: all at first; then only what names the user; then nothing.
        reach(element("hear-mute"), "the room's notification choices")
        chosen(element("hear-default"), "following the account to begin with")
        XCTAssertEqual(element("hear-default").label, "Default (All messages)")
        XCTAssertFalse(element("hear-all").isSelected)
        element("hear-mentions").tap()
        chosen(element("hear-mentions"), "mentions only, chosen")
        try await eventually("a rule for the room, at the server") {
            let rule = await mine.pushRule("room", roomId)
            return rule != nil && (rule?["actions"] as? [Any])?.contains { $0 as? String == "notify" } != true
        }
        element("hear-mute").tap()
        chosen(element("hear-mute"), "nothing heard, chosen")
        try await eventually("the room muted, at the server") { await mine.pushRule("override", roomId) != nil }
        shot("hearing")

        // Kept among the favourites from here too, as in Element X: a switch, which the server
        // keeps as the room's tag; and off again.
        XCTAssertFalse(isOn(toggle("favourite-room")), "not a favourite, as the room was made")
        flip("favourite-room")
        try await eventually("a favourite, as the server has it") { try await mine.tags(of: roomId) == ["m.favourite"] }
        flip("favourite-room")
        try await eventually("not a favourite any more, as the server has it") { try await mine.tags(of: roomId).isEmpty }
        XCTAssertFalse(isOn(toggle("favourite-room")), "off, as the server has it")

        // The whole room reported to those who run the server, with why.
        reach(element("report-room"), "the way to report the room")
        element("report-room").tap()
        answer("nothing but noise")
        app.alerts.buttons["Report"].tap()
        XCTAssertTrue(showing("Reported.").waitForExistence(timeout: 30), "word that it was reported")

        // Its conversation exported: gathered, and then the system asks where to save it,
        // under the room's name.
        reach(element("export-room"), "the way to export the conversation")
        touch(element("export-room"), until: element("export-go"), "the export's form")
        element("export-go").tap()
        let save = app.buttons.matching(NSPredicate(format: "label IN {'Save', 'Move'}")).firstMatch
        if !save.waitForExistence(timeout: 60) {
            add(XCTAttachment(string: app.debugDescription))
            shot("export-save")
            return XCTFail("the system's page for saving the export")
        }
        XCTAssertTrue(showing("\(room) two").exists, "the file named after the room")
        shot("export-save")
        // Saved there: the form is done with, and the room's info is back.
        save.tap()
        XCTAssertTrue(element("export-go").waitForNonExistence(timeout: 30), "saved, and the form gone")
        XCTAssertTrue(element("export-room").waitForExistence(timeout: 30), "the room's info again")
    }

    /// A room of an older version is upgraded from its settings by who runs it: asked first;
    /// then the new room is shown, which leads back to the older messages, and the old room
    /// leads to the new one in place of its box.
    func testUpgradingARoom() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "ole\(run)"
        try await lab.register(me, "ole-secret-1")
        let pat = try await lab.register("pat\(run)", "pat-secret-1", signedIn: true)
        let myId = "@\(me):\(pat.server)"
        let room = "Old shed \(run)"
        let roomId = try await pat.createOldRoom(named: room, invite: [myId])
        try await pat.promote(myId, in: roomId)
        try await pat.send("said in the old room", to: roomId)

        signIn(lab, me, "ole-secret-1")
        accept(room, saying: "said in the old room")
        touch(app.buttons["room-title"], until: element("room-settings"), "the room's info")
        touch(element("room-settings"), until: element("joining-invited"), "the room's settings")
        app.swipeUp()
        XCTAssertTrue(element("room-version").waitForExistence(timeout: 30), "the room's version")
        XCTAssertEqual(element("room-version").label, "Room version 10.")
        let upgrade = app.alerts.buttons["Upgrade"]
        touch(element("upgrade-room"), until: upgrade, "the question before upgrading", timeout: 10)
        shot("upgrade")
        upgrade.tap()

        // The new room, in place of the old: which says so at Pat's, and invites Pat.
        XCTAssertTrue(element("continues").waitForExistence(timeout: 60), "the new room, which continues the old")
        XCTAssertTrue(message("said in the old room").waitForNonExistence(timeout: 30), "another conversation than the old one")
        guard let newer = try await pat.state("m.room.tombstone", in: roomId)?["replacement_room"] as? String
        else { return XCTFail("the old room does not say where it went") }
        try await eventually("Pat invited to the new room") { try await pat.invitations().contains(newer) }
        shot("upgraded")

        // Back to what was said before: the old room, with the way to the new one in place
        // of its box; and from there to the new room again.
        element("older-messages").tap()
        XCTAssertTrue(message("said in the old room").waitForExistence(timeout: 60), "the older messages")
        XCTAssertTrue(element("follow-upgrade").waitForExistence(timeout: 30), "the way to the new room")
        XCTAssertFalse(element("composer").exists, "nothing to write in a room that was replaced")
        shot("replaced")
        element("follow-upgrade").tap()
        XCTAssertTrue(element("continues").waitForExistence(timeout: 60), "the new room again")
        XCTAssertTrue(element("composer").waitForExistence(timeout: 30), "where the conversation goes on")
    }

    /// A conversation exported as text: a line on top, then what was said and what happened,
    /// oldest first, each with when and who; and as JSON. Then only a period: no day after
    /// today can be chosen, the days up to yesterday hold nothing of it, today all of it, and a
    /// first day after the last is said to be wrong and not exported. (What is exported is
    /// shown, in place of the system's page that saves it: that one is in the test above.)
    func testExportingAConversation() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "yva\(run)"
        try await lab.register(me, "yva-secret-1")
        let zed = try await lab.register("zed\(run)", "zed-secret-1", signedIn: true)
        let room = "Firing log \(run)"
        let roomId = try await zed.createRoom(named: room, invite: ["@\(me):\(zed.server)"])
        try await zed.send("cone 6 reached", to: roomId)
        try await zed.sendFile(pngOf(.orange), named: "kiln.png", mime: "image/png", as: "m.image", to: roomId)
        try await zed.send("cooling now", to: roomId)

        app.launchArguments.append("--show-exports")
        signIn(lab, me, "yva-secret-1")
        accept(room, saying: "cooling now")
        touch(app.buttons["room-title"], until: element("people-row"), "the room's info")
        app.swipeUp()
        touch(element("export-room"), until: element("export-go"), "the export's form")
        chosen(element("export-text"), "as text, to begin with")
        shot("export")
        exportWatched()
        let exported = element("exported")
        XCTAssertTrue(exported.waitForExistence(timeout: 60), "what was exported")
        let text = exported.label
        XCTAssertTrue(text.hasPrefix("\(room), exported by Smaltino on 20"), "the line on top: \(text)")
        let lines = text.split(separator: "\n").map(String.init)
        func index(_ words: String) -> Int? { lines.firstIndex { $0.hasPrefix("[20") && $0.hasSuffix("] " + words) } }
        let (made, first, picture, last, joined) = (
            index("— zed\(run) created the room"), index("zed\(run): cone 6 reached"),
            index("zed\(run): [Picture: kiln.png]"), index("zed\(run): cooling now"), index("— \(me) joined"))
        guard let made, let first, let picture, let last, let joined else { return XCTFail("a line is missing: \(text)") }
        XCTAssertTrue(made < first && first < picture && picture < last && last < joined, "oldest first: \(text)")
        shot("exported")

        // As JSON: the same events, for programs.
        element("export-json").tap()
        element("export-go").tap()
        let json = expectation(for: NSPredicate(format: "label CONTAINS '\"cone 6 reached\"'"), evaluatedWith: exported)
        XCTAssertEqual(XCTWaiter().wait(for: [json], timeout: 60), .completed, "the export as JSON: \(exported.label.prefix(300))")
        XCTAssertNotNil(try? JSONSerialization.jsonObject(with: Data(exported.label.utf8)), "which is JSON")

        // Only a period, as text. It begins as a month back up to today; up to yesterday, it
        // holds nothing of what was said today.
        element("export-text").tap()
        element("export-period-some").tap()
        chosen(element("export-period-some"), "only a period")
        XCTAssertTrue(element("export-last-day").waitForExistence(timeout: 10), "the first and the last day")
        shot("export-period")
        let today = Date.now
        let yesterday = Calendar.current.date(byAdding: .day, value: -1, to: today)!
        let monthAgo = Calendar.current.date(byAdding: .month, value: -1, to: today)!
        // Each day a button, heard as its name with the day as its value, the name not a
        // second time beside it (DateField.swift).
        let written = { (date: Date) in date.formatted(Date.FormatStyle(date: .abbreviated, time: .omitted).locale(Locale(identifier: "en"))) }
        for (field, name, day) in [("export-first-day", "First day", monthAgo), ("export-last-day", "Last day", today)] {
            let date = app.buttons[field]
            XCTAssertTrue(date.exists, "the date field \(field), a button: \(element(field).debugDescription)")
            XCTAssertEqual(date.label, name, "what VoiceOver hears of \(field)")
            XCTAssertEqual(date.value as? String, written(day), "the day \(field) holds")
            // (XCTest shows a button's words inside it, which VoiceOver does not visit: the name
            // nowhere outside it.)
            let named = NSPredicate(format: "label == %@", name)
            XCTAssertEqual(app.staticTexts.matching(named).count, date.staticTexts.matching(named).count,
                           "\(name) heard once, as the button's name: \(element(field).debugDescription)")
        }
        // No day after today, as on the web and Android (tomorrow only where the calendar,
        // which opens on the day the field holds, shows it: not on a month's last day).
        let after = Calendar.current.date(byAdding: .day, value: 1, to: today)!
        let tomorrow = Calendar.current.isDate(after, equalTo: today, toGranularity: .month) ? [(after, false)] : []
        choosable(in: "export-last-day", [(today, true)] + tomorrow)
        chooseDay(yesterday, in: "export-last-day", shown: today)
        exportWatched()
        let header = NSPredicate(format: "label BEGINSWITH %@", "\(room), exported by Smaltino on 20")
        let asText = expectation(for: header, evaluatedWith: exported)
        XCTAssertEqual(XCTWaiter().wait(for: [asText], timeout: 60), .completed, "the period as text: \(exported.label.prefix(300))")
        let before = exported.label
        XCTAssertFalse(before.split(separator: "\n").contains { $0.hasPrefix("[20") } || before.contains("cone 6 reached"),
                       "nothing of today: \(before)")
        shot("exported-before")

        // A first day after the last: said so, and nothing to export.
        chooseDay(today, in: "export-first-day", shown: monthAgo)
        let backwards = element("export-period-problem")
        XCTAssertTrue(backwards.waitForExistence(timeout: 10), "the days the wrong way round, said")
        XCTAssertEqual(backwards.label, "The first day comes after the last.")
        XCTAssertFalse(element("export-go").isEnabled, "no export of days the wrong way round")
        shot("export-backwards")
        choosable(in: "export-first-day", [(today, true)] + tomorrow)

        // Today alone: all that was said.
        chooseDay(today, in: "export-last-day", shown: yesterday)
        XCTAssertTrue(backwards.waitForNonExistence(timeout: 10), "the days the right way round")
        XCTAssertTrue(element("export-go").isEnabled, "to be exported")
        exportWatched()
        let said = expectation(for: NSPredicate(format: "label CONTAINS %@", "zed\(run): cooling now"), evaluatedWith: exported)
        XCTAssertEqual(XCTWaiter().wait(for: [said], timeout: 60), .completed, "today: \(exported.label.prefix(300))")
        let todays = exported.label
        for words in ["zed\(run): cone 6 reached", "zed\(run): [Picture: kiln.png]", "zed\(run): cooling now"] {
            XCTAssertTrue(todays.contains("] " + words), "\(words), today: \(todays)")
        }
    }

    /// Starts the export, and looks at its form as often as XCTest can until it is done: at
    /// the progress, and at the words that say how far back in time it has come, which name
    /// today (all was said today). What is seen is checked; what is not, noted. In a room
    /// this small the core is done within the second XCTest takes over the touch, before a
    /// first look (on both lab servers; on the lab asaroton also with 300 messages more). With
    /// 3000 more it took some 3 s and both were seen, but sending those costs more than this
    /// test is worth.
    private func exportWatched() {
        let go = element("export-go")
        go.tap()
        let bar = element("export-progress")
        let today = Date.now.formatted(Date.FormatStyle(date: .abbreviated, time: .omitted).locale(Locale(identifier: "en")))
        let gathered = app.staticTexts.matching(identifier: "export-gathered")
        let back = gathered.matching(NSPredicate(format: "label BEGINSWITH 'Gathered ' AND label ENDSWITH %@",
                                                 " events, back to \(today)…")).firstMatch
        let elsewhere = gathered.matching(NSPredicate(format: "label CONTAINS ', back to ' AND NOT (label ENDSWITH %@)",
                                                      ", back to \(today)…")).firstMatch
        var seen = (bar: false, back: false)
        let until = Date().addingTimeInterval(60)
        while Date() < until, !go.isEnabled {
            if !seen.bar, bar.exists {
                seen.bar = true
                shot("export-progress")
            }
            if !seen.back, back.exists { seen.back = true }
            XCTAssertFalse(elsewhere.exists, "how far back, as a day other than today")
        }
        XCTAssertTrue(go.isEnabled, "the export, done")
        let what = [seen.bar ? "the progress" : nil, seen.back ? "back to today" : nil].compactMap { $0 }
        XCTContext.runActivity(named: what.isEmpty ? "Exported before a first look" : "Seen while exporting: " + what.joined(separator: ", ")) { _ in }
    }

    /// The export's days mirrored, as in a language written from the right: each day's name at
    /// the right of its row and the day, on its capsule, at the left; its calendar opens from
    /// it and closes with a touch beside it (DateField.swift). (The pictures show where the
    /// calendar points.)
    func testTheExportsDaysRightToLeft() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "ydi\(run)"
        let mine = try await lab.register(me, "ydi-secret-1", signedIn: true)
        let room = "Glaze book \(run)"
        let roomId = try await mine.createRoom(named: room, invite: [])
        try await mine.send("celadon", to: roomId)

        app.launchArguments += ["-AppleTextDirection", "YES", "-NSForceRightToLeftWritingDirection", "YES"]
        signIn(lab, me, "ydi-secret-1")
        let entry = app.buttons["room \(room)"]
        XCTAssertTrue(entry.waitForExistence(timeout: 60), "the room")
        touch(entry, until: message("celadon"), "the conversation")
        touch(app.buttons["room-title"], until: element("people-row"), "the room's info")
        app.swipeUp()
        touch(element("export-room"), until: element("export-go"), "the export's form")
        element("export-period-some").tap()
        XCTAssertTrue(element("export-last-day").waitForExistence(timeout: 10), "the first and the last day")
        let screen = app.windows.firstMatch.frame
        for (field, name) in [("export-first-day", "First day"), ("export-last-day", "Last day")] {
            let row = app.buttons[field]
            let words = row.staticTexts[name]
            let day = row.staticTexts.element(matching: NSPredicate(format: "label != %@", name))
            XCTAssertTrue(words.exists && day.exists, "the name and the day in \(field): \(row.debugDescription)")
            XCTAssertGreaterThan(words.frame.midX, screen.midX, "\(name) on the right")
            XCTAssertLessThan(day.frame.midX, screen.midX, "its day on the left")
        }
        shot("export-days-rtl")
        app.buttons["export-first-day"].tap()
        let days = app.datePickers.collectionViews.firstMatch
        XCTAssertTrue(days.waitForExistence(timeout: 10), "the calendar of the first day")
        shot("export-days-rtl-open")
        touchBesidePopover()
        XCTAssertTrue(days.waitForNonExistence(timeout: 10), "the calendar, closed")
    }

    /// One role goes for the name, the topic and the picture, or each has its own, under
    /// "Advanced": then the one choice for all three says that they differ, until they agree.
    func testNameTopicAndPictureTakeARoleEach() async throws {
        let lab = try Lab()
        let me = "ila\(Lab.run)"
        let mine = try await lab.register(me, "ila-secret-1", signedIn: true)
        let room = try await mine.createRoom(named: "Workshop", invite: [])
        let kinds = ["m.room.name", "m.room.topic", "m.room.avatar"]
        signIn(lab, me, "ila-secret-1")
        tap(app.buttons["room Workshop"], until: element("composer"), "the workshop")
        touch(app.buttons["room-title"], until: element("people-row"), "the room's info")
        let (roles, group, more) = (element("room-roles"), element("level-describe"), element("levels-advanced"))
        let (name, topic, avatar) = (element("level-name"), element("level-topic"), element("level-avatar"))
        func shows(_ rule: XCUIElement, _ role: String) -> Bool {
            rule.exists && (rule.value as? String == role || rule.label.contains(role))
        }
        func open() {
            reach(roles, "the way to the room's roles")
            touch(roles, until: group, "the room's roles")
            reach(more, "the roles apart")
            XCTAssertFalse(name.exists || topic.exists || avatar.exists, "folded at first")
        }
        func choose(_ rule: XCUIElement, _ role: String, _ expected: [Int]) async throws {
            reach(rule, "the role to change")
            try await eventually("it can be changed") { rule.isEnabled }
            rule.tap()
            let choice = app.buttons[role].firstMatch
            XCTAssertTrue(choice.waitForExistence(timeout: 10), "the choices")
            choice.tap()
            try await eventually("the three as the server has them: \(expected)") {
                guard let now = try await mine.state("m.room.power_levels", in: room) else { return false }
                let (events, usual) = (now["events"] as? [String: Any] ?? [:], now["state_default"] as? Int ?? 50)
                return kinds.map { events[$0] as? Int ?? usual } == expected
            }
            try await eventually("and here") { shows(rule, role) }
        }

        open()
        XCTAssertTrue(group.isEnabled && shows(group, "Moderators and admins"), group.debugDescription)
        touch(more, until: name, "the three roles")
        try await choose(topic, "Everyone", [50, 0, 50])
        XCTAssertTrue(shows(group, "Different roles") && !group.isEnabled, group.debugDescription)
        shot("room-levels-advanced")
        back()
        XCTAssertTrue(roles.waitForExistence(timeout: 30), "the info again")
        open()
        XCTAssertTrue(shows(group, "Different roles") && !group.isEnabled, group.debugDescription)
        touch(more, until: topic, "the roles as they were left")
        try await choose(topic, "Moderators and admins", [50, 50, 50])
        try await choose(group, "Admins only", [100, 100, 100])
        XCTAssertTrue([name, topic, avatar].allSatisfy { shows($0, "Admins only") }, "one choice for all three")
    }

    /// How a room is run, on a page behind its info: who may join, who may read what was
    /// said before, its address, what it takes to invite, and encryption; each as the server
    /// has it afterwards, and still so on a second look.
    func testHowARoomIsRun() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "wim\(run)"
        try await lab.register(me, "wim-secret-1")
        let xan = try await lab.register("xan\(run)", "xan-secret-1", signedIn: true)
        let myId = "@\(me):\(xan.server)"
        let room = "Wheel room \(run)"
        let roomId = try await xan.createRoom(named: room, invite: [myId])
        try await xan.promote(myId, in: roomId)
        try await xan.send("welcome", to: roomId)

        signIn(lab, me, "wim-secret-1")
        accept(room, saying: "welcome")
        touch(app.buttons["room-title"], until: element("room-settings"), "the room's info, with the way to its settings")
        touch(element("room-settings"), until: element("joining-invited"), "the room's settings")
        chosen(element("joining-invited"), "only those invited, as the room was made")
        shot("room-settings")

        // Who may join.
        element("joining-anyone").tap()
        chosen(element("joining-anyone"), "anyone, chosen")
        try await eventually("anyone may join, at Xan") {
            try await xan.state("m.room.join_rules", in: roomId)?["join_rule"] as? String == "public"
        }
        // Who may read what was said before.
        element("history-joined").tap()
        chosen(element("history-joined"), "from when they joined, chosen")
        try await eventually("read from joining on, at Xan") {
            try await xan.state("m.room.history_visibility", in: roomId)?["history_visibility"] as? String == "joined"
        }

        // Its address.
        let address = "#wheel-\(run):\(xan.server)"
        write(address, in: "room-address")
        element("save-address").tap()
        try await eventually("the address, at Xan") {
            try await xan.state("m.room.canonical_alias", in: roomId)?["alias"] as? String == address
        }
        XCTAssertTrue(element("save-address").waitForNonExistence(timeout: 30), "nothing left to save")
        // Listed by the server, for anyone to find; or, where a server lets no room be listed
        // (the lab Synapse does not), its refusal said: the page goes to it, and the switch
        // is as it was. (Touched where the switch is, once the page stands still: saving the
        // address put the keyboard away, and the form slides back under the finger.)
        let unlisted = try await xan.listed(roomId)
        XCTAssertFalse(unlisted, "not listed, to begin with")
        _ = app.keyboards.firstMatch.waitForNonExistence(timeout: 10)
        try await Task.sleep(for: .seconds(1))
        let listing = element("room-listed")
        listing.coordinate(withNormalizedOffset: CGVector(dx: 0.92, dy: 0.5)).tap()
        let refusal = element("settings-problem")
        try await eventually("the room listed, or the server's refusal said") {
            if try await xan.listed(roomId) { return true }
            return refusal.exists && refusal.isHittable
        }
        if try await xan.listed(roomId) {
            XCTAssertEqual(listing.value as? String, "1", "the switch, on")
        } else {
            XCTAssertFalse(refusal.label.isEmpty, "why the room is not listed")
            shot("listing-refused")
            reach(listing, "the switch again")
            XCTAssertEqual(listing.value as? String, "0", "the switch, as it was")
        }

        // Encryption, switched on for good: asked first.
        let encrypt = element("encrypt-room")
        reach(encrypt, "the way to switch encryption on")
        let on = app.alerts.buttons["Switch on"]
        touch(encrypt, until: on, "the question before encrypting", timeout: 10)
        on.tap()
        XCTAssertTrue(element("room-encrypted").waitForExistence(timeout: 30), "encrypted, here")
        try await eventually("encrypted, at Xan") { try await xan.state("m.room.encryption", in: roomId) != nil }

        // What it takes to invite someone: on a page of its own, as Element X has it.
        back()
        reach(element("room-roles"), "the way to the room's roles")
        touch(element("room-roles"), until: element("level-invite"), "the room's roles")
        let invite = element("level-invite")
        reach(invite, "who may invite")
        invite.tap()
        let admins = app.buttons["Admins only"].firstMatch
        XCTAssertTrue(admins.waitForExistence(timeout: 10), "the choices")
        admins.tap()
        try await eventually("only admins invite, at Xan") {
            try await xan.state("m.room.power_levels", in: roomId)?["invite"] as? Int == 100
        }
        try await eventually("the settings read again") { invite.exists && invite.isEnabled }
        shot("room-levels")

        // Put back: asked first, and left alone after "Cancel"; my own role stays.
        let reset = element("reset-levels")
        reach(reset, "the way to reset the permissions")
        let confirm = app.alerts.buttons["Reset permissions"]
        touch(reset, until: confirm, "the question before resetting")
        shot("room-levels-reset")
        app.alerts.buttons["Cancel"].tap()
        XCTAssertTrue(confirm.waitForNonExistence(timeout: 10), "the question put away")
        let kept = try await xan.state("m.room.power_levels", in: roomId)
        XCTAssertEqual(kept?["invite"] as? Int, 100, "only admins invite, still")
        touch(reset, until: confirm, "the question again")
        confirm.tap()
        try await eventually("anyone invites, and I am an admin still, at Xan") {
            guard let now = try await xan.state("m.room.power_levels", in: roomId) else { return false }
            // (A server may leave out what is the usual.)
            return now["invite"] as? Int ?? 0 == 0 && (now["users"] as? [String: Any])?[myId] as? Int == 100
        }

        // Back to the info, and in again: as it was left.
        back()
        reach(element("room-settings"), "the way to the room's settings again")
        touch(element("room-settings"), until: element("joining-anyone"), "the room's settings again")
        chosen(element("joining-anyone"), "anyone may join, still")
        chosen(element("history-joined"), "read from joining on, still")
    }

    /// A room made in a space lets the space's members in, as its settings say, naming the
    /// space; set to let them in and have anyone else ask, it is so at the server, and still
    /// so on a second look.
    func testARoomInASpaceLetsItsMembersInOrHasOthersAsk() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "yrs\(run)"
        let mine = try await lab.register(me, "yrs-secret-1", signedIn: true)
        let (room, studio) = ("Kiln \(run)", "Studio \(run)")
        // Made as Smaltino makes a room in a space: its members may join it.
        let roomId = try await mine.createRoom(named: room, invite: [])
        let spaceId = try await mine.createSpace(named: studio, children: [roomId])
        try await mine.setState("m.space.parent", key: spaceId, ["via": [mine.server], "canonical": true], in: roomId)
        let allow: [[String: Any]] = [["type": "m.room_membership", "room_id": spaceId]]
        try await mine.setState("m.room.join_rules", ["join_rule": "restricted", "allow": allow], in: roomId)

        signIn(lab, me, "yrs-secret-1")
        let entry = app.buttons["room \(room)"]
        XCTAssertTrue(entry.waitForExistence(timeout: 60), "the room")
        touch(entry, until: app.buttons["room-title"], "the conversation")
        touch(app.buttons["room-title"], until: element("room-settings"), "the room's info")
        touch(element("room-settings"), until: element("joining-space-members"), "the room's settings")
        chosen(element("joining-space-members"), "the space's members, as the room was made")
        XCTAssertTrue(element("joining-space-members").label.contains("Members of \(studio)"), "the space, named")
        shot("room-settings-space")
        element("joining-asking-space-members").tap()
        chosen(element("joining-asking-space-members"), "its members or anyone who asks, chosen")
        try await eventually("its members or anyone who asks, at the server") {
            try await mine.state("m.room.join_rules", in: roomId)?["join_rule"] as? String == "knock_restricted"
        }

        // Back to the info, and in again: as it was left.
        back()
        reach(element("room-settings"), "the way to the room's settings again")
        touch(element("room-settings"), until: element("joining-asking-space-members"), "the room's settings again")
        chosen(element("joining-asking-space-members"), "its members or anyone who asks, still")
        XCTAssertTrue(element("joining-asking-space-members").label.contains("anyone else may ask"), "the choice, in its words")
    }
}
