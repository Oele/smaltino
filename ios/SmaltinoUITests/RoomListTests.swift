import XCTest

/// The room list: its sections, which fold away; what a long press on a room offers
/// (favourite, low priority, unread or read, how much to hear of it, reporting, leaving), and how much is
/// heard of a room as chosen on another device, there and in its info; the rooms that were
/// left; an invitation that says who sent it by Matrix ID, declined with its sender ignored.
/// Spaces, the open conversation and what was written in it are in `RoomListMoreTests`.
final class RoomListTests: RoomListTest {
    /// A clipped chip can still be tapped. Compare with its full width before
    /// Clear appeared, keeping the picture even if the bounds fail the check.
    private func checkFavourite(_ before: CGRect, picture: String) {
        let favourite = roomFilter("Favourites")
        let strip = element("conversation-filters")
        let clear = app.buttons["conversation-filter-clear"]
        if favourite.exists { still(favourite) }
        let chip = favourite.exists ? favourite.frame : .zero
        let row = strip.exists ? strip.frame : .zero
        let button = clear.exists ? clear.frame : .zero
        let screen = app.windows.firstMatch.frame
        note("\(picture): before \(before), favourite \(chip), strip \(row), clear \(button), screen \(screen)")
        shot(picture)
        XCTAssertTrue(favourite.isSelected && favourite.isHittable)
        XCTAssertTrue(clear.isHittable)
        XCTAssertTrue([before, chip, row, button, screen].allSatisfy { !$0.isEmpty })
        XCTAssertEqual(chip.width, before.width, accuracy: 0.5, "the whole chip")
        XCTAssertTrue(screen.insetBy(dx: -0.5, dy: -0.5).contains(button), "Clear on screen")
        XCTAssertTrue(row.intersection(screen).insetBy(dx: -0.5, dy: -0.5).contains(chip), "inside the visible strip")
        XCTAssertTrue(chip.maxX <= button.minX + 0.5 || chip.minX >= button.maxX - 0.5, "beside Clear")
        standsStill(favourite, at: chip, "Favourites while taking the picture")
    }

    /// A single timeline, filters with overlapping room types, compact invitations,
    /// and a room moving above a DM when a new message arrives.
    func testConversationsFollowRecentActivityAndFilterWithChips() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "ada\(run)"
        try await lab.register(me, "ada-secret-1")
        let bo = try await lab.register("bo\(run)", "bo-secret-1", signedIn: true)
        let myId = "@\(me):\(bo.userId.split(separator: ":", maxSplits: 1)[1])"
        // An installation upgrading with its old grouped preference still opens the timeline.
        app.launchArguments += ["-rooms-grouped", "YES"]
        signIn(lab, me, "ada-secret-1")

        XCTAssertTrue(showing("No conversations yet.").waitForExistence(timeout: 60))
        chooseRoomFilter("Unread")
        XCTAssertTrue(showing("No conversations match this filter.").waitForExistence(timeout: 30))
        clearRoomFilters()
        XCTAssertTrue(showing("No conversations yet.").waitForExistence(timeout: 30))

        let (wheel, kiln) = ("Wheel \(run)", "Kiln \(run)")
        let wheelId = try await bo.createRoom(named: wheel, invite: [myId])
        try await bo.send("the wheel is free", to: wheelId)
        _ = try await bo.createRoom(named: kiln, invite: [myId])
        let talkId = try await bo.createDirect(with: myId)
        try await bo.send("just between us", to: talkId)

        // Three invitations, under a heading of their own. Two are accepted: a
        // conversation of two, and a room.
        XCTAssertTrue(element("section-Invites").waitForExistence(timeout: 60))
        XCTAssertTrue(app.buttons["accept \(wheel)"].waitForExistence(timeout: 60), "the invitation to \(wheel), in sight by itself")
        XCTAssertTrue(element("section-Invites").waitForExistence(timeout: 30), "the invitations' heading")
        shot("invites")
        tap(app.buttons["accept \(wheel)"], until: message("the wheel is free"), "the room, joined")
        back()
        let talk = app.buttons.matching(NSPredicate(format: "identifier BEGINSWITH 'accept ' AND NOT identifier CONTAINS %@", kiln)).firstMatch
        tap(talk, until: message("just between us"), "the conversation of two, joined")
        back()

        // The direct conversation and the room share the timeline.
        let room = app.buttons["room \(wheel)"]
        let person = app.buttons.matching(NSPredicate(format: "identifier BEGINSWITH 'room ' AND identifier CONTAINS %@", "bo\(run)")).firstMatch
        XCTAssertTrue(room.waitForExistence(timeout: 30), "the room in the list")
        XCTAssertTrue(person.waitForExistence(timeout: 30), "the conversation of two in the list")
        XCTAssertFalse(element("section-People").exists, "people and rooms start together")
        try await bo.send("the newest message", to: talkId)
        wait(person, says: "the newest message", "the direct chat updated")
        XCTAssertFalse(person.label.contains("bo\(run): "), "his name is on the row already: \(person.label)")
        try await eventually("the newest message first") { person.frame.minY < room.frame.minY }
        shot("recent-conversations")
        let unread = roomFilter("Unread")
        let direct = roomFilter("DMs")
        XCTAssertFalse(app.buttons["conversation-filter-clear"].exists)
        XCTAssertLessThan(unread.frame.midX, direct.frame.midX)
        XCTAssertEqual(unread.frame.midY, direct.frame.midY, accuracy: 1, "the choices share a row")
        let unfiltered = roomFilter("Favourites").frame
        chooseRoomFilter("DMs")
        XCTAssertTrue(room.waitForNonExistence(timeout: 30))
        XCTAssertTrue(person.waitForExistence(timeout: 30))
        XCTAssertFalse(element("section-Invites").exists)
        person.press(forDuration: 1)
        app.buttons["room-favourite"].tap()
        XCTAssertTrue(person.waitForExistence(timeout: 30), "a favourite DM stays among the DMs")

        // The only favourite is a DM. Changing the kind keeps the other choice
        // and leaves no result, even though each filter on its own has a match.
        XCTAssertTrue(app.buttons["conversation-filter-clear"].isHittable)
        chooseRoomFilter("Favourites")
        XCTAssertTrue(person.waitForExistence(timeout: 30))
        XCTAssertTrue(direct.isSelected)
        XCTAssertFalse(room.exists)
        checkFavourite(unfiltered, picture: "conversation-filter-chips")
        chooseRoomFilter("Rooms")
        XCTAssertTrue(showing("No conversations match this filter.").waitForExistence(timeout: 30))
        XCTAssertFalse(direct.isSelected)
        XCTAssertTrue(roomFilter("Favourites").isSelected)

        // Invitations replace the whole combination. Only the outstanding invitation
        // appears, with its actions available, until a joined-room filter replaces it.
        chooseRoomFilter("Invitations")
        let invitation = app.buttons["accept \(kiln)"]
        XCTAssertTrue(invitation.waitForExistence(timeout: 30))
        XCTAssertFalse(room.exists || person.exists)
        XCTAssertFalse(roomFilter("Rooms").isSelected || roomFilter("Favourites").isSelected)
        shot("conversation-filter-invitations")
        chooseRoomFilter("Mentions")
        XCTAssertTrue(showing("No conversations match this filter.").waitForExistence(timeout: 30))
        XCTAssertFalse(roomFilter("Invitations").isSelected)
        XCTAssertFalse(invitation.exists)
        chooseRoomFilter("Mentions", selected: false)
        XCTAssertTrue(room.waitForExistence(timeout: 30))
        XCTAssertTrue(person.waitForExistence(timeout: 30))
        XCTAssertFalse(app.buttons["conversation-filter-clear"].exists)

        chooseRoomFilter("Favourites")
        XCTAssertTrue(room.waitForNonExistence(timeout: 30))
        XCTAssertTrue(person.waitForExistence(timeout: 30))
        person.press(forDuration: 1)
        app.buttons["room-favourite"].tap()
        XCTAssertTrue(person.waitForNonExistence(timeout: 30))
        XCTAssertTrue(showing("No conversations match this filter.").waitForExistence(timeout: 30))
        clearRoomFilters()
        XCTAssertTrue(room.waitForExistence(timeout: 30))
        XCTAssertTrue(person.waitForExistence(timeout: 30))
        XCTAssertEqual(heading(over: app.buttons["accept \(kiln)"]), "Invites")
        XCTAssertLessThan(element("section-Invites").frame.minY, person.frame.minY)
        try await bo.send("glaze tomorrow", to: wheelId)
        wait(room, says: "1 unread", "one unread, said on the row")
        try await bo.send("bring an apron", to: wheelId)
        wait(room, says: "2 unread", "two unread, said on the row")
        try await eventually("the room moves above the direct conversation") { room.frame.minY < person.frame.minY }
        let invites = element("section-Invites")
        invites.tap()
        XCTAssertTrue(app.buttons["accept \(kiln)"].waitForNonExistence(timeout: 30))
        XCTAssertTrue(room.exists && person.exists)
        app.terminate()
        app.launchArguments = []
        app.launch()
        XCTAssertTrue(room.waitForExistence(timeout: 60), "the list after a restart")
        XCTAssertTrue(person.exists)
        XCTAssertFalse(app.buttons["accept \(kiln)"].exists, "invitations stay folded")
        // Another one comes: they stand open again, with both.
        let clay = "Clay \(run)"
        _ = try await bo.createRoom(named: clay, invite: [myId])
        XCTAssertTrue(app.buttons["accept \(clay)"].waitForExistence(timeout: 60), "the new one, in sight by itself")
        XCTAssertTrue(app.buttons["accept \(kiln)"].exists, "with the one from before")
        shot("invites-open-again")
        element("section-Invites").tap()
        XCTAssertTrue(app.buttons["accept \(clay)"].waitForNonExistence(timeout: 30))
        expandSection("Invites")
        XCTAssertTrue(app.buttons["accept \(kiln)"].waitForExistence(timeout: 30))
    }

    /// What is drawn changes on this device. VoiceOver and the filters still have
    /// the actual counts and know where the user was named.
    func testUnreadDotsKeepCountsAndMentionsForVoiceOver() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "eve\(run)"
        let eve = try await lab.register(me, "eve-secret-1", signedIn: true)
        let rod = try await lab.register("rod\(run)", "rod-secret-1", signedIn: true)
        let plainId = try await rod.createRoom(named: "Kiln", invite: [eve.userId])
        let namedId = try await rod.createRoom(named: "Wheel", invite: [eve.userId])
        let lowId = try await rod.createRoom(named: "Shelf", invite: [eve.userId])
        for id in [plainId, namedId, lowId] {
            try await eve.join(id)
            try await eve.send("Ready", to: id)
        }
        app.launchArguments += ["-brightness", "light"]
        signIn(lab, me, "eve-secret-1")
        let plain = app.buttons["room Kiln"]
        let named = app.buttons["room Wheel"]
        let folded = element("section-Low priority")
        tend("Shelf", "room-low-priority", says: "Mark as low priority")
        XCTAssertTrue(folded.waitForExistence(timeout: 30))
        try await rod.send("Top shelf", to: lowId)
        try await rod.send("Bring clay", to: plainId)
        wait(plain, says: "1 unread", "one waiting")
        try await rod.send("And glaze", to: plainId)
        let html = "<a href=\"https://matrix.to/#/\(eve.userId)\">\(me)</a>, your turn"
        try await rod.send("\(me), your turn", html: html, mentioning: [eve.userId], to: namedId)

        // The entire row is a single button. Measure the badge at its end
        // in the actual picture, independently of what the button says.
        let gold = Colour(red: 0x7E, green: 0x57, blue: 0x0F)
        let red = Colour(red: 0xBA, green: 0x1A, blue: 0x1A)
        func width(_ row: XCUIElement, _ colour: Colour) -> CGFloat {
            guard row.exists else { return 0 }
            let frame = row.frame
            let end = CGRect(x: frame.maxX - 80, y: frame.minY, width: 80, height: frame.height)
            return box(of: colour, in: end)?.width ?? 0
        }
        func words() async throws {
            wait(plain, says: "2 unread", "the real number of messages", seconds: 60)
            wait(named, says: "1 unread, with a mention of you", "the mention", seconds: 60)
            try await eventually("one room put aside with one message") {
                folded.exists && (folded.value as? String) == "1, 1 unread"
            }
        }
        try await words()
        try await eventually("numbers in the list and the folded header by default") {
            width(plain, gold) >= 17 && width(folded, gold) >= 17 && width(named, red) >= 20
        }
        let numbered = width(named, red)
        shot("unread-counts")

        let key = "show-unread-counts"
        openSettings("conversations")
        let counts = toggle(key)
        XCTAssertTrue(isOn(counts))
        XCTAssertTrue(counts.label.contains("Show unread counts"))
        XCTAssertTrue(counts.label.contains("Turn off to show dots in the conversation list."))
        flip(key)
        XCTAssertFalse(isOn(counts))
        shot("unread-setting")
        closeAccount()

        func dots() async throws {
            try await words()
            try await eventually("two gold dots and a red @ without its digit") {
                let mention = width(named, red)
                return mention >= 17 && mention < numbered - 3
                    && abs(width(plain, gold) - 10) < 2 && abs(width(folded, gold) - 10) < 2
            }
        }
        try await dots()
        shot("unread-dots")
        app.terminate()
        app.launchArguments = ["--mute", "-brightness", "light"]
        app.launch()
        try await dots()
        shot("unread-dots-relaunch")

        chooseRoomFilter("Mentions")
        XCTAssertTrue(plain.waitForNonExistence(timeout: 30))
        wait(named, says: "1 unread, with a mention of you", "the mention still matches")
        clearRoomFilters()
        tap(plain, until: message("And glaze"), "the unread messages")
        back()
        wait(plain, says: " unread", not: true, "the messages read")
        try await eventually("no dot after reading") { plain.exists && width(plain, gold) == 0 }
        tend("Kiln", "room-unread", says: "Mark as unread")
        wait(plain, says: "1 unread", "marked by hand")
        try await eventually("the manual dot") { abs(width(plain, gold) - 10) < 2 }
        shot("unread-marked")

        openSettings("conversations")
        XCTAssertFalse(isOn(toggle(key)))
        flip(key)
        XCTAssertTrue(isOn(counts))
        closeAccount()
        try await eventually("counts restored, the manual mark still a dot") {
            abs(width(plain, gold) - 10) < 2 && abs(width(named, red) - numbered) < 2 && width(folded, gold) >= 17
        }
        shot("unread-restored")
        tend("Kiln", "room-unread", says: "Mark as read")
        wait(plain, says: " unread", not: true, "manual mark cleared")
        tap(named, until: message("your turn"), "the mention")
        back()
        wait(named, says: " unread", not: true, "mention read")
        try await eventually("the two marks gone") {
            plain.exists && named.exists && width(plain, gold) == 0 && width(named, red) == 0
        }
        shot("unread-cleared")
    }

    /// A long press on a room: kept among the favourites, put aside as of low priority
    /// (never both), marked as unread and as read. The account's other devices hear of it.
    func testALongPressKeepsARoomAmongTheFavouritesPutsItAsideAndMarksIt() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "cas\(run)"
        let mine = try await lab.register(me, "cas-secret-1", signedIn: true)
        let dee = try await lab.register("dee\(run)", "dee-secret-1", signedIn: true)
        let name = "Shelf \(run)"
        let roomId = try await dee.createRoom(named: name, invite: [mine.userId])
        try await mine.join(roomId)
        try await dee.send("the top shelf is yours", to: roomId)

        signIn(lab, me, "cas-secret-1")
        let row = app.buttons["room \(name)"]
        XCTAssertTrue(row.waitForExistence(timeout: 60), "the room in the list")
        // Read once, so that nothing waits in it.
        tap(row, until: message("the top shelf is yours"), "the conversation")
        back()
        wait(row, says: "unread", not: true, "nothing unread")
        // A favourite remains in the timeline and also appears under its filter.
        tend(name, "room-favourite", says: "Add to favourites", picture: "room-menu")
        try await eventually("a favourite, as the server has it") { try await mine.tags(of: roomId) == ["m.favourite"] }
        XCTAssertFalse(app.buttons["conversation-filter-clear"].exists)
        let unfiltered = roomFilter("Favourites").frame
        chooseRoomFilter("Favourites")
        XCTAssertTrue(row.waitForExistence(timeout: 30))
        checkFavourite(unfiltered, picture: "favourite")

        // Putting a favourite aside removes it from the filter and folds it in the timeline.
        tend(name, "room-low-priority", says: "Mark as low priority")
        XCTAssertTrue(row.waitForNonExistence(timeout: 30))
        clearRoomFilters()
        XCTAssertTrue(element("section-Low priority").waitForExistence(timeout: 30))
        XCTAssertFalse(row.exists, "the low-priority section starts compact")
        expandSection("Low priority")
        try await eventually("the room under Low priority") { self.heading(over: row) == "Low priority" }
        try await eventually("of low priority only, as the server has it") { try await mine.tags(of: roomId) == ["m.lowpriority"] }
        shot("low-priority")
        tend(name, "room-low-priority", says: "Remove from low priority")
        XCTAssertTrue(element("section-Low priority").waitForNonExistence(timeout: 30))
        try await eventually("no tag left") { try await mine.tags(of: roomId).isEmpty }
        tend(name, "room-favourite", says: "Add to favourites")
        try await eventually("a favourite again") { try await mine.tags(of: roomId) == ["m.favourite"] }
        tend(name, "room-favourite", says: "Remove from favourites")
        try await eventually("favourite removed") { try await mine.tags(of: roomId).isEmpty }

        // Marked as unread, the row says so until it is marked as read.
        tend(name, "room-unread", says: "Mark as unread")
        wait(row, says: "1 unread", "unread, said on the row")
        try await eventually("marked unread, as the server has it") { try await mine.markedUnread(roomId) }
        chooseRoomFilter("Unread")
        XCTAssertTrue(row.waitForExistence(timeout: 30), "manually unread matches the filter")
        shot("marked-unread")
        tend(name, "room-unread", says: "Mark as read")
        XCTAssertTrue(row.waitForNonExistence(timeout: 30), "marking read takes it out of Unread")
        clearRoomFilters()
        wait(row, says: "unread", not: true, "read again")
        try await eventually("marked read, as the server has it") { try await !mine.markedUnread(roomId) }
    }

    /// How much to hear of a room, from a long press on it: the choices of its info, in
    /// a menu of their own, the one that holds ticked. What is chosen there the room's info
    /// shows, and what is chosen in the info is ticked there; the server has each.
    func testALongPressChoosesHowMuchToHearOfARoomAsItsInfoDoes() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "ona\(run)"
        let mine = try await lab.register(me, "ona-secret-1", signedIn: true)
        let pim = try await lab.register("pim\(run)", "pim-secret-1", signedIn: true)
        let name = "Bell \(run)"
        let roomId = try await pim.createRoom(named: name, invite: [mine.userId])
        try await mine.join(roomId)
        try await pim.send("the bell rings at noon", to: roomId)

        signIn(lab, me, "ona-secret-1")
        let row = app.buttons["room \(name)"]
        XCTAssertTrue(row.waitForExistence(timeout: 60), "the room in the list")

        // The account's default to begin with, then muted from the list.
        hear(name, "mute", says: "Mute", ticked: "default", picture: "room-menu-hearing")
        try await eventually("the room muted, at the server") { await mine.pushRule("override", roomId) != nil }

        // The room's info has it muted; all messages chosen there.
        tap(row, until: message("the bell rings at noon"), "the conversation")
        let info = app.buttons["room-title"]
        XCTAssertTrue(info.waitForExistence(timeout: 30), "the way to the room's info")
        tap(info, until: element("people-row"), "the room's info")
        reach(element("hear-mute"), "how much is heard of the room, in its info")
        chosen(element("hear-mute"), "muted, as chosen in the list")
        element("hear-all").tap()
        chosen(element("hear-all"), "all messages, chosen in the info")
        XCTAssertFalse(element("hear-default").isSelected, "a choice of its own even though it agrees with the account")
        try await eventually("not muted any more, at the server") { await mine.pushRule("override", roomId) == nil }

        // Back in the list, its menu ticks all messages; mentions only chosen there.
        app.navigationBars.buttons.firstMatch.tap()
        XCTAssertTrue(element("composer").waitForExistence(timeout: 30), "the conversation again")
        back()
        hear(name, "mentions", says: "Mentions only", ticked: "all")
        try await eventually("mentions only, at the server") {
            let rule = await mine.pushRule("room", roomId)
            return rule != nil && (rule?["actions"] as? [Any])?.contains { $0 as? String == "notify" } != true
        }
        // And ticked there the next time. Following the account again takes the room's rule away.
        hear(name, "default", says: "Default (All messages)", ticked: "mentions", picture: "room-menu-mentions")
        try await eventually("the room has no rule of its own") { await mine.pushRule("room", roomId) == nil }
        let item = waitTicked(name, "default", "the default again after removing the rule")
        putAway(item("default"))
    }

    /// A room's menu in the list shows how much is heard of the room as it was chosen on
    /// another device, when it next opens: its row asks again whenever sync brings the
    /// account's rules (it asked once, as it came into sight). iOS does not change a menu that
    /// is open: it shows what held as it opened. (The web's and Android's change while open.)
    func testARoomsMenuShowsHowMuchIsHeardOfItAsChosenOnAnotherDevice() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "uma\(run)"
        let elsewhere = try await lab.register(me, "uma-secret-1", signedIn: true)
        let name = "Slab \(run)"
        let roomId = try await elsewhere.createRoom(named: name, invite: [])
        try await elsewhere.send("the slab is wedged", to: roomId)

        signIn(lab, me, "uma-secret-1")
        XCTAssertTrue(app.buttons["room \(name)"].waitForExistence(timeout: 60), "the room in the list")
        var item = waitTicked(name, "default", "the account's setting, as the room was made")
        XCTAssertEqual(item("default").label, "Default (All messages)")
        putAway(item("all"))

        // Muted on another device, with the menu closed: ticked when it is opened again. (Again
        // until it is, for half a minute: sync brings the rules in its own time, and a menu
        // opened just before shows what held then.)
        try await elsewhere.mute(roomId)
        try await eventually("the room muted, at the server") { await elsewhere.pushRule("override", roomId) != nil }
        item = waitTicked(name, "mute", "muted on another device, ticked in the menu opened again")
        putAway(item("mute"))
    }

    /// A change on another device reaches the open room info. After a trip back to the list,
    /// the room's menu and the reopened info both show the next change.
    func testARoomsInfoFollowsHowMuchIsHeardOfItWhileOpen() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "vic\(run)"
        let elsewhere = try await lab.register(me, "vic-secret-1", signedIn: true)
        let name = "Wedge \(run)"
        let roomId = try await elsewhere.createRoom(named: name, invite: [])
        try await elsewhere.send("the clay is wedged", to: roomId)
        try await elsewhere.mute(roomId)

        signIn(lab, me, "vic-secret-1")
        let row = app.buttons["room \(name)"]
        func openInfo() {
            XCTAssertTrue(row.waitForExistence(timeout: 60), "the room in the list")
            tap(row, until: message("the clay is wedged"), "the conversation")
            let info = app.buttons["room-title"]
            XCTAssertTrue(info.waitForExistence(timeout: 30), "the way to the room's info")
            tap(info, until: element("people-row"), "the room's info")
            reach(element("hear-mute"), "how much is heard of the room, in its info")
        }

        openInfo()
        chosen(element("hear-mute"), "muted, in the info")
        try await elsewhere.unmute(roomId)
        let standard = element("hear-default"), all = element("hear-all")
        chosen(standard, "the account's default again, from the other device, in the info that stayed open")
        XCTAssertEqual(standard.label, "Default (All messages)")
        XCTAssertFalse(element("hear-mute").isSelected, "muted no more")

        // All messages explicitly, even though that is the default too.
        all.tap()
        chosen(all, "all messages for this room")
        XCTAssertFalse(standard.isSelected)
        try await eventually("an explicit rule for all messages") {
            let rule = await elsewhere.pushRule("room", roomId)
            return (rule?["actions"] as? [Any])?.contains { $0 as? String == "notify" } == true
        }
        // The other device changes the account's default for this kind of room.
        _ = try await lab.call("PUT", "/_matrix/client/v3/pushrules/global/underride/.m.rule.room_one_to_one/actions",
                               ["actions": [String]()], token: elsewhere.token)
        wait(standard, says: "Default (Mentions only)", "the new default shown beside the room's choice")
        XCTAssertTrue(all.isSelected)
        XCTAssertFalse(standard.isSelected)
        shot("hearing-override")
        standard.tap()
        chosen(standard, "following the new default")
        XCTAssertFalse(all.isSelected || element("hear-mentions").isSelected)
        try await eventually("the room's rule taken away") { await elsewhere.pushRule("room", roomId) == nil }
        shot("hearing-default")

        app.navigationBars.buttons.firstMatch.tap()
        XCTAssertTrue(element("composer").waitForExistence(timeout: 30), "the conversation again")
        back()

        // An open menu keeps its original tick. Reopen it as sync catches up, first checking
        // that the list has lost the original mute before the other device mutes again.
        func checkMenu(_ which: String, picture: String? = nil) async throws {
            try await eventually("only \(which) ticked in the room's menu") {
                let item = openHearing(name)
                defer { putAway(item("all")) }
                guard ticked(item) == [which] else { return false }
                if let picture { shot(picture) }
                return true
            }
        }
        try await checkMenu("default")
        try await elsewhere.mute(roomId)
        try await checkMenu("mute", picture: "room-menu-muted-again")

        openInfo()
        chosen(element("hear-mute"), "muted again on the other device while back in the list")
        XCTAssertFalse(standard.isSelected || all.isSelected)
        XCTAssertFalse(element("hear-mentions").isSelected)
        shot("room-info-muted-again")
    }

    /// Look at only these rooms. Other tests may be using the same proxy.
    private func reports(in rooms: [String], through proxy: String) async throws -> [(room: String, reason: String)] {
        let result = try await askProxy(proxy, "POST", "/_proxy/log", [
            "method": "POST", "path": #"/rooms/[^/]+/report(?:\?|$)"#, "bodies": true,
        ])
        let requests = try XCTUnwrap(result as? [[String: Any]])
        return try requests.compactMap { request in
            let path = try XCTUnwrap(request["path"] as? String)
            let decoded = try XCTUnwrap(URLComponents(string: path)?.path)
            guard let room = rooms.first(where: { decoded.hasSuffix("/rooms/\($0)/report") }) else { return nil }
            XCTAssertEqual(request["upstream"] as? Int, 200, "the server accepted the report")
            let body = try XCTUnwrap(request["body"] as? String)
            let json = try JSONSerialization.jsonObject(with: Data(body.utf8)) as? [String: Any]
            return (room, try XCTUnwrap(json?["reason"] as? String))
        }
    }

    /// The report goes to the server only after confirmation, for the room pressed then.
    func testReportingARoomFromTheListAsksBeforeSending() async throws {
        let lab = try Lab()
        let proxy = try XCTUnwrap(labProxy(), "the lab proxy started by scripts/ios.sh test")
        let run = Lab.run
        let me = "ida\(run)"
        let mine = try await lab.register(me, "ida-secret-1", signedIn: true)
        let quiet = "Clay \(run)", noisy = "Kiln \(run)"
        let clay = try await mine.createRoom(named: quiet, invite: [])
        let kiln = try await mine.createRoom(named: noisy, invite: [])

        signIn(Lab(through: proxy), me, "ida-secret-1")
        let asked = app.alerts["Report this room?"]
        let why = asked.textFields.firstMatch
        tend(quiet, "room-report", says: "Report room")
        XCTAssertTrue(why.waitForExistence(timeout: 30))
        XCTAssertTrue(asked.staticTexts.matching(NSPredicate(format: "label CONTAINS %@", quiet)).firstMatch.exists)
        why.tap()
        why.typeText("cancel this")
        asked.buttons["Cancel"].tap()
        XCTAssertTrue(asked.waitForNonExistence(timeout: 30))
        XCTAssertTrue(app.buttons["room \(quiet)"].exists)

        tend(noisy, "room-report", says: "Report room")
        XCTAssertTrue(why.waitForExistence(timeout: 30))
        XCTAssertEqual(why.placeholderValue, "Reason (optional)")
        let explanation = "It is reported to those who run your server. Nobody in it is told."
        let message = NSPredicate(format: "label CONTAINS %@ AND label CONTAINS %@", noisy, explanation)
        XCTAssertTrue(asked.staticTexts.matching(message).firstMatch.exists)
        let draft = why.value as? String ?? ""
        XCTAssertTrue(draft.isEmpty || draft == why.placeholderValue, "the cancelled reason is gone")
        why.tap()
        why.typeText("Noise from the kiln")
        shot("report-from-list")
        let before = try await reports(in: [clay, kiln], through: proxy)
        XCTAssertTrue(before.isEmpty, "neither cancelling nor opening the question sent anything")
        asked.buttons["Report"].tap()
        XCTAssertTrue(showing("Reported.").waitForExistence(timeout: 30))
        let sent = try await reports(in: [clay, kiln], through: proxy)
        XCTAssertEqual(sent.map { $0.room }, [kiln], "only the second room, once")
        XCTAssertEqual(sent.map { $0.reason }, ["Noise from the kiln"], "no words kept from the cancelled report")
        let joined = try await mine.joinedRooms()
        XCTAssertEqual(Set(joined), [clay, kiln], "reporting leaves both rooms in the list")
    }

    /// Leaving from the long press asks first. A room that was left is kept at the list's
    /// end: joined again where the room lets one, or forgotten.
    func testARoomIsLeftFromTheListJoinedAgainAndForgotten() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "eli\(run)"
        let mine = try await lab.register(me, "eli-secret-1", signedIn: true)
        let fen = try await lab.register("fen\(run)", "fen-secret-1", signedIn: true)
        let (name, crate) = ("Slip \(run)", "Crate \(run)")
        let roomId = try await fen.createPublicRoom(named: name, alias: "slip\(run)")
        try await mine.join(roomId)
        try await fen.send("slip is mixed", to: roomId)
        let crateId = try await fen.createRoom(named: crate, invite: [mine.userId])
        try await mine.join(crateId)

        signIn(lab, me, "eli-secret-1")
        let row = app.buttons["room \(name)"]
        XCTAssertTrue(row.waitForExistence(timeout: 60), "the room in the list")
        XCTAssertFalse(app.buttons["rooms-left"].exists, "no rooms left yet")

        // Asked first: "Cancel" leaves everything as it was.
        let asked = app.alerts["Leave \(name)?"]
        tend(name, "room-leave", says: "Leave room")
        XCTAssertTrue(asked.waitForExistence(timeout: 30), "the question before leaving")
        XCTAssertTrue(asked.staticTexts["You will stop receiving its messages."].exists, "what leaving means")
        shot("leave-asked")
        asked.buttons["Cancel"].tap()
        XCTAssertTrue(asked.waitForNonExistence(timeout: 30), "the question, gone")
        XCTAssertTrue(row.exists, "the room, still there")

        // "Leave" takes the room from the list; Fen is alone in it.
        tend(name, "room-leave", says: "Leave room")
        XCTAssertTrue(asked.waitForExistence(timeout: 30), "the question again")
        asked.buttons["Leave"].tap()
        XCTAssertTrue(row.waitForNonExistence(timeout: 30), "the room, gone from the list")
        try await eventually("only Fen is in the room") { try await fen.joined(in: roomId) == [fen.userId] }

        // Among the rooms left, at the list's end: joined again from there.
        let left = app.buttons["rooms-left"]
        XCTAssertTrue(left.waitForExistence(timeout: 30), "the way to the rooms left")
        XCTAssertEqual(left.label, "Rooms you left (1)")
        shot("rooms-left")
        tap(left, until: app.buttons["join-again \(name)"], "the rooms left")
        XCTAssertTrue(showing("Forgetting a room lets your server let go of it").exists, "what forgetting does")
        shot("left-rooms")
        tap(app.buttons["join-again \(name)"], until: message("slip is mixed"), "the room, joined again")
        try await eventually("back in the room, as the server has it") { try await fen.joined(in: roomId).count == 2 }
        back()
        XCTAssertTrue(row.waitForExistence(timeout: 30), "the room in the list again")
        XCTAssertTrue(left.waitForNonExistence(timeout: 30), "no rooms left any more")

        // Left once more, and forgotten: gone from there too.
        tend(name, "room-leave", says: "Leave room")
        XCTAssertTrue(asked.waitForExistence(timeout: 30), "the question once more")
        asked.buttons["Leave"].tap()
        XCTAssertTrue(row.waitForNonExistence(timeout: 30), "the room, gone again")
        try await eventually("left, and kept as such by the server") { try await mine.left().contains(roomId) }
        tap(left, until: app.buttons["forget \(name)"], "the rooms left, again")
        app.buttons["forget \(name)"].tap()
        XCTAssertTrue(showing("No rooms left.").waitForExistence(timeout: 30), "nothing left to forget")
        app.buttons["close"].tap()
        XCTAssertTrue(app.buttons["start"].waitForExistence(timeout: 30), "the list again")
        XCTAssertFalse(left.exists, "no way to rooms left: there are none")
        try await eventually("forgotten, as the server has it") { try await !mine.left().contains(roomId) }

        // A room one was banned from is among the rooms left as well: said so, and not to
        // be joined again.
        try await fen.ban(mine.userId, from: crateId)
        XCTAssertTrue(app.buttons["room \(crate)"].waitForNonExistence(timeout: 30), "the room one was banned from, gone from the list")
        XCTAssertTrue(left.waitForExistence(timeout: 30), "the way to the rooms left, again")
        tap(left, until: app.buttons["forget \(crate)"], "the rooms left, with the one banned from")
        XCTAssertTrue(showing("You were banned").exists, "said as banned")
        XCTAssertFalse(app.buttons["join-again \(crate)"].exists, "not to be joined again")
        shot("banned")
        app.buttons["close"].tap()
        XCTAssertTrue(app.buttons["start"].waitForExistence(timeout: 30), "the list again")
    }

    /// Both ways to decline and report target the named room. Cancelling leaves the
    /// invitation unanswered and the next question empty. Neither path ignores the sender.
    func testInvitationsCanBeDeclinedAndReportedFromTheListAndWhenOpened() async throws {
        let lab = try Lab()
        let proxy = try XCTUnwrap(labProxy(), "the lab proxy started by scripts/ios.sh test")
        let run = Lab.run
        let me = "lia\(run)"
        let mine = try await lab.register(me, "lia-secret-1", signedIn: true)
        let sender = try await lab.register("jon\(run)", "jon-secret-1", signedIn: true)
        let first = "Flyers \(run)", second = "Adverts \(run)"
        let flyers = try await sender.createRoom(named: first, invite: [mine.userId])
        let adverts = try await sender.createRoom(named: second, invite: [mine.userId])
        let rooms = [flyers, adverts]

        signIn(Lab(through: proxy), me, "lia-secret-1")
        expandSection("Invites")
        let dots = app.buttons["invitation-more \(first)"]
        XCTAssertTrue(dots.waitForExistence(timeout: 60))
        XCTAssertEqual(dots.label, "More about \(first)")
        let button = app.buttons["decline-report \(first)"]
        tap(dots, until: button, "the menu of the invitation's row")
        shot("invitation-menu")
        let question = app.alerts["Decline and report \(first)?"]
        let why = question.textFields.firstMatch
        tap(button, until: why, "the report from the invitation's row")
        XCTAssertEqual(why.placeholderValue, "Reason (optional)")
        why.tap()
        why.typeText("cancel this")
        question.buttons["Cancel"].tap()
        XCTAssertTrue(question.waitForNonExistence(timeout: 10))
        let stillInvited = try await sender.invited(in: flyers)
        XCTAssertEqual(stillInvited, [mine.userId])
        tap(dots, until: button, "the menu again")
        tap(button, until: why, "the question again")
        let draft = why.value as? String ?? ""
        XCTAssertTrue(draft.isEmpty || draft == why.placeholderValue)
        why.tap()
        why.typeText(" Unwanted flyers ")
        shot("invitation-report")
        let before = try await reports(in: rooms, through: proxy)
        XCTAssertTrue(before.isEmpty, "no report before confirmation")
        question.buttons["Decline and report"].tap()
        XCTAssertTrue(dots.waitForNonExistence(timeout: 30))
        try await eventually("the first invitation declined") { try await sender.invited(in: flyers).isEmpty }
        let sent = try await reports(in: rooms, through: proxy)
        XCTAssertEqual(sent.map { $0.room }, [flyers])
        XCTAssertEqual(sent.map { $0.reason }, ["Unwanted flyers"])

        let opened = app.buttons["invitation-decline-report"]
        tap(app.buttons["invitation \(second)"], until: opened, "the other invitation")
        let asked = app.alerts["Decline and report \(second)?"]
        tap(opened, until: asked, "the report from the open invitation")
        XCTAssertTrue(asked.staticTexts.matching(NSPredicate(format: "label CONTAINS %@", "Nobody in it is told.")).firstMatch.exists)
        asked.buttons["Decline and report"].tap()
        XCTAssertTrue(app.buttons["start"].waitForExistence(timeout: 30), "the list again")
        try await eventually("the second invitation declined") { try await sender.invited(in: adverts).isEmpty }
        let both = try await reports(in: rooms, through: proxy)
        XCTAssertEqual(both.map { $0.room }, rooms, "just one report for each invitation")
        XCTAssertEqual(both.map { $0.reason }, ["Unwanted flyers", ""])
        let ignored = try await mine.ignored()
        XCTAssertEqual(ignored, [], "the person who invited was not ignored")
    }

    /// The report succeeded, but the server refused the decline. The invitation is
    /// still answerable from either place without sending the report again.
    func testAReportedInvitationCanStillBeDeclinedAfterARefusal() async throws {
        let lab = try Lab()
        let proxy = try XCTUnwrap(labProxy(), "the lab proxy started by scripts/ios.sh test")
        let run = Lab.run
        let me = "ida\(run)"
        let mine = try await lab.register(me, "ida-secret-1", signedIn: true)
        let sender = try await lab.register("lio\(run)", "lio-secret-1", signedIn: true)
        let name = "Posters \(run)"
        let room = try await sender.createRoom(named: name, invite: [mine.userId])
        let opaque = room.dropFirst().prefix { $0 != ":" }
        let path = "/rooms/[^/]*" + NSRegularExpression.escapedPattern(for: String(opaque)) + "[^/]*/leave"
        let rule = try await askProxy(proxy, "POST", "/_proxy/rules", [
            "method": "POST", "path": path, "times": 1, "action": "answer", "status": 403,
            "json": ["errcode": "M_FORBIDDEN", "error": "Not now."],
        ]) as? [String: Any]
        let id = try XCTUnwrap(rule?["id"] as? Int)
        addTeardownBlock { _ = try? await askProxy(proxy, "DELETE", "/_proxy/rules/\(id)") }

        signIn(Lab(through: proxy), me, "ida-secret-1")
        expandSection("Invites")
        let report = app.buttons["decline-report \(name)"]
        let dots = app.buttons["invitation-more \(name)"]
        XCTAssertTrue(dots.waitForExistence(timeout: 60), "the dots under the invitation")
        tap(dots, until: report, "the menu of the invitation's row")
        let question = app.alerts["Decline and report \(name)?"]
        tap(report, until: question, "the report from the invitation's row")
        question.buttons["Decline and report"].tap()
        let partial = element("invitation-report-unconfirmed")
        XCTAssertTrue(partial.waitForExistence(timeout: 30))
        XCTAssertEqual(partial.label, "The room was reported. The invitation may still be open.")
        tap(dots, until: app.buttons["decline-ignore \(name)"], "the menu again")
        XCTAssertFalse(report.exists, "not to be reported again")
        app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.95)).tap()
        XCTAssertTrue(app.buttons["decline-ignore \(name)"].waitForNonExistence(timeout: 10), "the menu closed")
        let stillInvited = try await sender.invited(in: room)
        XCTAssertEqual(stillInvited, [mine.userId])

        let decline = app.buttons["invitation-decline"]
        tap(app.buttons["invitation \(name)"], until: decline, "the invitation still opens")
        XCTAssertTrue(partial.exists)
        XCTAssertFalse(app.buttons["invitation-decline-report"].exists)
        decline.tap()
        XCTAssertTrue(app.buttons["start"].waitForExistence(timeout: 30), "the list again")
        try await eventually("the invitation declined") { try await sender.invited(in: room).isEmpty }
        let sent = try await reports(in: [room], through: proxy)
        XCTAssertEqual(sent.map { $0.room }, [room], "declining sent no second report")
    }

    /// An invitation declined with who sent it ignored from then on: asked once more.
    func testAnInvitationIsDeclinedAndItsSenderIgnored() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "gus\(run)"
        let mine = try await lab.register(me, "gus-secret-1", signedIn: true)
        let hal = try await lab.register("hal\(run)", "hal-secret-1", signedIn: true)
        let name = "Noise \(run)"
        let roomId = try await hal.createRoom(named: name, invite: [mine.userId])

        signIn(lab, me, "gus-secret-1")
        expandSection("Invites")
        let decline = app.buttons["decline-ignore \(name)"]
        // In the menu behind the dots under the row, named with the room to VoiceOver.
        let dots = app.buttons["invitation-more \(name)"]
        XCTAssertTrue(dots.waitForExistence(timeout: 60), "the dots under the invitation")
        XCTAssertEqual(dots.label, "More about \(name)")
        // Who sent it, by name and, under that, by Matrix ID, which no look-alike name can take.
        let invitation = element("invitation \(name)")
        XCTAssertTrue(invitation.label.contains("Invitation from hal\(run)"), "who invited, by name: \(invitation.label)")
        XCTAssertTrue(invitation.label.contains(hal.userId), "who invited, by Matrix ID: \(invitation.label)")

        // Asked once more, with what it means; "Cancel" leaves the invitation.
        let asked = app.alerts["Decline and ignore hal\(run)?"]
        tap(dots, until: decline, "the menu")
        tap(decline, until: asked, "the question")
        XCTAssertTrue(asked.staticTexts.matching(NSPredicate(format: "label CONTAINS %@", "they cannot invite you again")).firstMatch.exists,
                      "what ignoring means")
        shot("decline-ignore")
        asked.buttons["Cancel"].tap()
        XCTAssertTrue(asked.waitForNonExistence(timeout: 30), "the question, gone")
        XCTAssertTrue(dots.exists, "the invitation, still there")
        let before = try await mine.ignored()
        XCTAssertEqual(before, [], "nobody ignored yet")

        // Said yes: the invitation is gone, and Hal is ignored.
        tap(dots, until: decline, "the menu again")
        tap(decline, until: asked, "the question again")
        asked.buttons["Decline and ignore"].tap()
        XCTAssertTrue(dots.waitForNonExistence(timeout: 30), "the invitation, gone")
        try await eventually("Hal is ignored, as the server has it") { try await mine.ignored() == [hal.userId] }
        try await eventually("nobody is invited to the room any more") { try await hal.invited(in: roomId).isEmpty }
    }
}

/// What the tests of the room list share.
@MainActor
class RoomListTest: AppTest {
    private let headings = ["Invites", "Low priority"]

    /// The heading something in the list stands under: the nearest one above it.
    func heading(over row: XCUIElement) -> String? {
        guard row.exists else { return nil }
        let top = row.frame.minY
        return headings
            .compactMap { title -> (String, CGFloat)? in
                let heading = element("section-\(title)")
                return heading.exists && heading.frame.minY < top ? (title, heading.frame.minY) : nil
            }
            .max { $0.1 < $1.1 }?.0
    }

    /// Presses long on the room's row, and chooses from what is offered about it the thing
    /// the tests know as `what`, which says `says`.
    func tend(_ room: String, _ what: String, says: String, picture: String? = nil) {
        let row = app.buttons["room \(room)"]
        let choice = app.buttons[what]
        // A long press offered nothing once (against Synapse, in one run of four; why is
        // not known: two dozen presses right after the row had moved to another heading
        // did not show it again). So the row is pressed once it stands still, and again if
        // nothing was offered; should a press have ended as a touch, which opens the room,
        // that is come back from; and giving up, this says what is on screen.
        for _ in 0..<4 where !choice.exists {
            if !row.exists && element("composer").exists { back() }
            XCTAssertTrue(row.waitForExistence(timeout: 30), "the room \(room) in the list; \(onScreen)")
            still(row)
            notNowToSavingThePassword(seconds: 0)
            row.press(forDuration: 1)
            _ = choice.waitForExistence(timeout: 8)
        }
        XCTAssertTrue(choice.exists, "what can be done about \(room); \(onScreen)")
        XCTAssertEqual(choice.label, says)
        if let picture { shot(picture) }
        // (iOS's offer to keep the password can come this late, and takes the touch.)
        for _ in 0..<3 where choice.exists {
            notNowToSavingThePassword(seconds: 0)
            choice.tap()
            if choice.waitForNonExistence(timeout: 8) { return }
        }
        XCTAssertTrue(choice.waitForNonExistence(timeout: 30), "what was offered about \(room), gone again")
    }

    /// Presses long on the room's row, opens the choice of how much to hear of it among what
    /// is offered, sees that `ticked` ("default", "all", "mentions" or "mute") is the one ticked there,
    /// and chooses `how`, which says `says`.
    func hear(_ room: String, _ how: String, says: String, ticked: String, picture: String? = nil) {
        let item = waitTicked(room, ticked, "the current choice for \(room)")
        let choice = item(how)
        XCTAssertEqual(choice.label, says)
        still(choice)
        if let picture { shot(picture) }
        for _ in 0..<3 where choice.exists {
            notNowToSavingThePassword(seconds: 0)
            choice.tap()
            if choice.waitForNonExistence(timeout: 8) { return }
        }
        XCTAssertTrue(choice.waitForNonExistence(timeout: 30), "what was offered about \(room), gone again")
    }

    /// Presses long on the room's row and opens the choice of how much to hear of it among
    /// what is offered (as in `tend`, for its reasons). Gives each choice by "default", "all",
    /// "mentions" or "mute".
    func openHearing(_ room: String) -> (String) -> XCUIElement {
        let row = app.buttons["room \(room)"]
        // (By its words too: a menu within a menu may not carry its name for the tests.)
        let notifications = app.buttons
            .matching(NSPredicate(format: "identifier == 'room-notifications' OR label == 'Notifications'")).firstMatch
        // (Its choices by their words as well: in the submenu iOS gives them no identifier,
        // as seen on iOS 27.2.)
        let words = ["all": "All messages", "mentions": "Mentions only", "mute": "Mute"]
        let item = { (which: String) in
            if which == "default" {
                let standard = NSPredicate(format: "identifier == 'room-hear-default' OR label BEGINSWITH 'Default ('")
                return self.app.buttons.matching(standard).firstMatch
            }
            return self.app.buttons.matching(NSPredicate(format: "identifier == %@ OR label == %@",
                                                         "room-hear-\(which)", words[which] ?? which)).firstMatch
        }
        let choice = item("all")
        for _ in 0..<4 where !notifications.exists {
            if !row.exists && element("composer").exists { back() }
            XCTAssertTrue(row.waitForExistence(timeout: 30), "the room \(room) in the list; \(onScreen)")
            still(row)
            notNowToSavingThePassword(seconds: 0)
            row.press(forDuration: 1)
            _ = notifications.waitForExistence(timeout: 8)
        }
        XCTAssertTrue(notifications.exists, "how much to hear of \(room), offered; \(onScreen)")
        XCTAssertTrue(notifications.label.hasPrefix("Notifications"), "it says \(notifications.label)")
        for _ in 0..<3 where !choice.exists {
            notifications.tap()
            _ = choice.waitForExistence(timeout: 8)
        }
        XCTAssertTrue(choice.exists, "the choices of how much to hear of \(room); \(onScreen)")
        return item
    }

    /// Which of the choices `item` gives (`openHearing`) are ticked, once they stand still.
    func ticked(_ item: (String) -> XCUIElement) -> [String] {
        still(item("all"))
        return ["default", "all", "mentions", "mute"].filter { item($0).images["checkmark"].exists }
    }

    /// Waits until `which` alone is ticked among the choices `item` gives (`openHearing`).
    /// A menu already open never changes, so open it again while waiting for sync.
    func waitTicked(_ room: String, _ which: String, _ what: String, seconds: Double = 30) -> (String) -> XCUIElement {
        let until = Date().addingTimeInterval(seconds)
        var item = openHearing(room)
        while ticked(item) != [which] && Date() < until {
            putAway(item("all"))
            Thread.sleep(forTimeInterval: 2)
            item = openHearing(room)
        }
        XCTAssertEqual(ticked(item), [which], "\(what); \(onScreen)")
        return item
    }

    /// Puts a menu away with a touch above it, until `shown` (something in it) is gone.
    func putAway(_ shown: XCUIElement) {
        for _ in 0..<3 where shown.exists {
            app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.08)).tap()
            _ = shown.waitForNonExistence(timeout: 5)
        }
        XCTAssertFalse(shown.exists, "put away")
    }

    /// Waits until `element` is the one chosen among its kind.
    func chosen(_ element: XCUIElement, _ what: String, timeout: TimeInterval = 30) {
        let selected = expectation(for: NSPredicate(format: "isSelected == true"), evaluatedWith: element)
        XCTAssertEqual(XCTWaiter().wait(for: [selected], timeout: timeout), .completed, what)
    }

    /// What is on screen, in a few words: said when something is not as it should be.
    var onScreen: String {
        let shown = headings.filter { element("section-\($0)").exists }
            .map { "\($0) \(element("section-\($0)").value as? String ?? "")".trimmingCharacters(in: .whitespaces) }
        return "on screen: the headings \(shown), \(element("composer").exists ? "a conversation" : "no conversation"), \(app.alerts.count) alerts"
    }

    /// Waits until what `element` says holds `text` (or, with `not`, no longer does).
    func wait(_ element: XCUIElement, says text: String, not: Bool = false, _ what: String, seconds: Double = 30) {
        let until = Date().addingTimeInterval(seconds)
        while Date() < until {
            if element.exists && element.label.contains(text) != not { return }
            Thread.sleep(forTimeInterval: 0.5)
        }
        XCTFail("not within \(Int(seconds)) s: \(what); it says \"\(element.exists ? element.label : "nothing: it is not there")\"")
    }

    /// A picture of the screen, without iOS's offer to keep the password over it (which
    /// can come late).
    @discardableResult
    override func shot(_ name: String) -> Bool {
        notNowToSavingThePassword(seconds: 0)
        return super.shot(name)
    }

    /// Back from a conversation to the rooms.
    func back() {
        app.navigationBars.buttons.firstMatch.tap()
        XCTAssertTrue(app.buttons["start"].waitForExistence(timeout: 30), "the room list again")
    }
}

extension Someone {
    /// Makes a conversation of two with `userId`, who is invited to it.
    func createDirect(with userId: String) async throws -> String {
        let answer = try await lab.call("POST", "/_matrix/client/v3/createRoom", [
            "preset": "trusted_private_chat", "is_direct": true, "invite": [userId],
        ], token: token)
        return answer["room_id"] as! String
    }

    /// Makes a space that holds `children`: one anyone may join, at the address
    /// `#alias:server`, or without an address one for those invited only, `invite` among them.
    func createSpace(named name: String, alias: String? = nil, invite: [String] = [], children: [String]) async throws -> String {
        var asked: [String: Any] = ["name": name, "preset": alias == nil ? "private_chat" : "public_chat",
                                    "invite": invite, "creation_content": ["type": "m.space"]]
        if let alias { asked["room_alias_name"] = alias }
        let answer = try await lab.call("POST", "/_matrix/client/v3/createRoom", asked, token: token)
        let space = answer["room_id"] as! String
        let server = String(userId.split(separator: ":", maxSplits: 1)[1])
        for child in children {
            _ = try await lab.call("PUT", "/_matrix/client/v3/rooms/\(part(space))/state/m.space.child/\(part(child))",
                                   ["via": [server]], token: token)
        }
        return space
    }

    /// Bans someone from a room this account runs.
    func ban(_ userId: String, from roomId: String) async throws {
        _ = try await lab.call("POST", "/_matrix/client/v3/rooms/\(part(roomId))/ban", ["user_id": userId], token: token)
    }

    /// What the room's state says under `type` and `key`; nothing where it says nothing.
    func state(of roomId: String, _ type: String, _ key: String = "") async -> [String: Any]? {
        try? await lab.call("GET", "/_matrix/client/v3/rooms/\(part(roomId))/state/\(type)/\(part(key))", token: token)
    }

    /// The names of the tags this account keeps the room under, in order.
    func tags(of roomId: String) async throws -> [String] {
        let answer = try await lab.call("GET", "/_matrix/client/v3/user/\(part(userId))/rooms/\(part(roomId))/tags", token: token)
        return Array((answer["tags"] as? [String: Any] ?? [:]).keys).sorted()
    }

    /// Keeps a room under a tag, as another app of this account would: "m.favourite", "u.Work".
    func tag(_ roomId: String, _ name: String) async throws {
        _ = try await lab.call("PUT", "/_matrix/client/v3/user/\(part(userId))/rooms/\(part(roomId))/tags/\(part(name))", [:], token: token)
    }

    /// Whether this account has the room marked as unread.
    func markedUnread(_ roomId: String) async throws -> Bool {
        for type in ["m.marked_unread", "com.famedly.marked_unread"] {
            if let kept = try? await lab.call("GET", "/_matrix/client/v3/user/\(part(userId))/rooms/\(part(roomId))/account_data/\(type)",
                                              token: token), let unread = kept["unread"] as? Bool {
                return unread
            }
        }
        return false
    }

    /// The rooms this account has left and the server still keeps for it: not those it forgot.
    func left() async throws -> [String] {
        let nowhere = "!\(UUID().uuidString):nowhere.invalid"
        let filter = #"{"room":{"include_leave":true,"not_rooms":["\#(nowhere)"],"timeline":{"limit":1}},"presence":{"types":[]},"account_data":{"types":[]}}"#
        let answer = try await lab.call("GET", "/_matrix/client/v3/sync?timeout=0&filter=\(part(filter))", token: token)
        return Array((((answer["rooms"] as? [String: Any])?["leave"] as? [String: Any]) ?? [:]).keys)
    }

    /// The rooms this account is in.
    func joinedRooms() async throws -> [String] {
        let answer = try await lab.call("GET", "/_matrix/client/v3/joined_rooms", token: token)
        return answer["joined_rooms"] as? [String] ?? []
    }

    private func part(_ text: String) -> String {
        text.addingPercentEncoding(withAllowedCharacters: .alphanumerics.union(CharacterSet(charactersIn: "-._~")))!
    }
}
