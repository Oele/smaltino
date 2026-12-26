import XCTest

/// The lists of rooms, drawn as the lists of people are (ListRow, SectionHeader), as
/// Android's RoomsLookTest has them: the conversation timeline with a compact invitation
/// and a low-priority room, filtered conversations, rooms left, search results and a
/// space's rooms with one still to join. Each is kept as a picture (`rooms-…`), and measured
/// (ListLook.swift): each row is as tall as its kind is, its picture and words begin where a
/// list of its own (or the field, in a form) has them, the headers' words are in line with
/// them, and the badges at the ends of rows and of a folded header end in line, 16 points
/// from the edge.
final class RoomsLookTests: RoomListTest {
    /// Every screen pictured is looked over for accessibility as well (Audit.swift).
    override var audited: Bool { true }

    func testARoomLeftOnAnotherDeviceWhileTheAppIsStopped() async throws {
        let lab = try Lab()
        let name = "pia\(Lab.run)"
        let pia = try await lab.register(name, "pia-secret-1", signedIn: true)
        let studio = try await pia.createRoom(named: "Old studio", invite: [])
        let kiln = try await pia.createRoom(named: "Kiln club", invite: [])
        try await pia.send("The kiln is warm.", to: kiln)

        signIn(lab, name, "pia-secret-1")
        let studioRow = app.buttons["room Old studio"]
        let kilnRow = app.buttons["room Kiln club"]
        XCTAssertTrue(studioRow.waitForExistence(timeout: 60), "Old studio before shutdown")
        XCTAssertTrue(kilnRow.waitForExistence(timeout: 60), "Kiln club before shutdown")

        app.terminate()
        try await pia.leave(studio)
        app.launchArguments = ["--mute"]
        app.launch()

        XCTAssertTrue(kilnRow.waitForExistence(timeout: 60), "Kiln club after relaunch")
        XCTAssertTrue(studioRow.waitForNonExistence(timeout: 60), "Old studio left the conversation list")
        let left = app.buttons["rooms-left"]
        XCTAssertTrue(left.waitForExistence(timeout: 60), "the rooms left after relaunch")
        let forgetStudio = app.buttons["forget Old studio"]
        tap(left, until: forgetStudio, "Old studio is among the rooms left")
        app.buttons["close"].tap()
        XCTAssertTrue(forgetStudio.waitForNonExistence(timeout: 15), "the rooms left, closed")
        tap(kilnRow, until: message("The kiln is warm."), "Kiln club still opens")
    }

    /// A long name of one's own over the room list: on one line in the bar, cut short where it
    /// would reach the search beside it, at the usual size of text and at a large one (the bar
    /// caps the size of its text), and whole to VoiceOver as the button's value, as the web's
    /// button reads it. The audit's finding of the cut is passed over for that, and only for
    /// that (Audit.swift, `accountName`): the screen the test ends on is the large one.
    /// Pictures: `account-long-name`, `account-long-name-large`.
    func testALongNameOfOnesOwnIsCutShortInTheBarAndWholeToVoiceOver() async throws {
        let lab = try Lab()
        let me = "cleo\(Lab.run)"
        let cleo = try await lab.register(me, "cleo-secret-1", signedIn: true)
        let name = "Clementine Bartholomew-Oosterhout of the Northern Studio"
        try await cleo.giveName(name)
        for large in [false, true] {
            if app.state != .notRunning { app.terminate() }
            app.launchArguments = ["--forget-everything", "--mute"]
            if large { app.launchArguments += ["-UIPreferredContentSizeCategoryName", "UICTContentSizeCategoryAccessibilityL"] }
            signIn(lab, me, "cleo-secret-1", device: large ? .later : .first)
            let account = app.navigationBars.buttons["account"]
            try await eventually("the long name over the list") { account.exists && account.value as? String == name }
            still(account)
            XCTAssertEqual(account.label, "Account", "what VoiceOver hears first")
            let bar = app.navigationBars.firstMatch.frame
            let search = app.navigationBars.buttons["search-open"]
            let frame = account.frame
            note("account-long-name large \(large): the bar \(bar), account \(frame), search \(search.frame)")
            XCTAssertTrue(frame.minY >= bar.minY - 1 && frame.maxY <= bar.maxY + 1, "in the bar's one row: \(frame), \(bar)")
            XCTAssertLessThanOrEqual(frame.maxX, search.frame.minX, "clear of the search: \(frame), \(search.frame)")
            shot(large ? "account-long-name-large" : "account-long-name")
        }
    }

    /// The rooms left at the largest size of text, in English, Dutch and Spanish: what can be
    /// done about a room, "Forget" and then "Join again", stands side by side at the row's end
    /// where both fit there, and one under the other where they do not (`WrappingAnswers`),
    /// ending 16 from the edge, every word of each read whole on the screen by Vision's text
    /// recognition. Side by side at AX5 they had "Verget", "en" beside "Opni", "euw", "deeln",
    /// "emen" in Dutch, and "Volv", "er a", "unirt", "e" in Spanish. As Android's and the web's.
    /// Pictures: `rooms-left-<language>-ax5`.
    func testTheRoomsLeftsAnswersReadWholeInEveryLanguageAtTheLargestText() async throws {
        // (Every language looked at, even where one before it was not as it should be.)
        continueAfterFailure = true
        let lab = try Lab()
        let name = "lena\(Lab.run)"
        let lena = try await lab.register(name, "lena-secret-1", signedIn: true)
        signIn(lab, name, "lena-secret-1")
        // (Left once the app is signed in: the first sync tells of no room left before.)
        let studio = try await lena.createRoom(named: "Old studio", invite: [])
        XCTAssertTrue(app.buttons["room Old studio"].waitForExistence(timeout: 60), "the room, in the list")
        try await lena.leave(studio)
        XCTAssertTrue(app.buttons["rooms-left"].waitForExistence(timeout: 60), "the way to the rooms left")
        let languages: [(code: String, answers: [String])] = [
            ("en", ["Forget", "Join again"]),
            ("nl", ["Vergeten", "Opnieuw deelnemen"]),
            ("es", ["Olvidar", "Volver a unirte"]),
        ]
        for language in languages {
            let what = "\(language.code) at AX5"
            app.terminate()
            app.launchArguments = ["--mute", "-UIPreferredContentSizeCategoryName", "UICTContentSizeCategoryAccessibilityXXXL",
                                   "-AppleLanguages", "(\(language.code))"]
            app.launch()
            let away = app.buttons["rooms-left"]
            XCTAssertTrue(away.waitForExistence(timeout: 60), "\(what): the way to the rooms left")
            for _ in 0..<6 where !away.isHittable { app.swipeUp() }
            let forget = app.buttons["forget Old studio"]
            let join = app.buttons["join-again Old studio"]
            tap(away, until: forget, "\(what): the rooms left")
            settle()
            shot("rooms-left-\(language.code)-ax5")
            let row = element("left Old studio").frame
            note("\(what): row \(row), forget \(forget.frame), join \(join.frame)")
            XCTAssertEqual(join.frame.maxX, row.maxX - 16, accuracy: 1, "\(what): the main answer ends the row, 16 from its edge")
            XCTAssertGreaterThanOrEqual(forget.frame.minX, row.minX + 16, "\(what): forgetting, within the row")
            if forget.frame.maxY > join.frame.minY {
                XCTAssertLessThanOrEqual(forget.frame.maxX, join.frame.minX, "\(what): side by side, forgetting first")
            }
            for (button, words) in zip([forget, join], language.answers) {
                let read = recognised(in: button.frame.insetBy(dx: -4, dy: -4))
                let seen = read.split(whereSeparator: \.isWhitespace)
                for word in words.split(separator: " ") {
                    XCTAssertTrue(seen.contains(word), "\(what): “\(word)” whole on the screen, read as \(read.debugDescription)")
                }
            }
            app.buttons["close"].tap()
            XCTAssertTrue(forget.waitForNonExistence(timeout: 30), "\(what): the rooms left, closed")
        }
    }

    func testEveryListOfRooms() async throws {
        let lab = try Lab()
        let run = Lab.run
        let pia = try await lab.register("pia\(run)", "pia-secret-1", signedIn: true)
        let ada = try await lab.register("ada\(run)", "ada-secret-1", signedIn: true)
        try await ada.giveName("Ada Vermeer")
        try await ada.setPicture(pngOf(blue.ui, width: 96, height: 96), mime: "image/png")
        try await pia.giveName("Pia Vermeer")

        // An invitation; her own rooms, one to leave, and one the server lists.
        _ = try await ada.createRoom(named: "Glaze swap", invite: [pia.userId])
        let notes = try await pia.createRoom(named: "Notes", invite: [])
        let oldNews = try await pia.createRoom(named: "Old news", invite: [ada.userId])
        try await ada.join(oldNews)
        let oldStudio = try await pia.createRoom(named: "Old studio", invite: [])
        _ = try await pia.createPublicRoom(named: "Kiln share", alias: "kiln-share-\(run)")
        // Ada's: rooms she invites Pia to, one Pia is then banned from, a space with a room
        // Pia is in and one she is not, a room the server lists with its topic, and a
        // conversation of the two of them.
        let kiln = try await ada.createRoom(named: "Kiln club", invite: [pia.userId])
        let wheel = try await ada.createRoom(named: "Wheel room", invite: [pia.userId])
        let noisy = try await ada.createRoom(named: "Noisy corner", invite: [pia.userId])
        let raku = try await ada.createRoom(named: "Raku", invite: [pia.userId])
        let throwing = try await ada.createPublicRoom(named: "Throwing", alias: "throwing-\(run)")
        let space = try await ada.createSpace(named: "Pottery club", invite: [pia.userId], children: [raku, throwing])
        _ = try await ada.createListedRoom(named: "Clay swap", alias: "clay-swap-\(run)", topic: "Buckets of leftover clay")
        let direct = try await ada.createDirect(with: pia.userId)
        for room in [kiln, wheel, noisy, space, raku, direct] { try await pia.join(room) }
        // Two favourites, one put aside; and the conversation with Ada one of two, as her
        // account keeps it (as an app that accepts it does).
        try await pia.tag(kiln, "m.favourite")
        try await pia.tag(wheel, "m.favourite")
        try await pia.tag(oldNews, "m.lowpriority")
        try await pia.keepDirect(direct, with: ada.userId)
        // A call going on; what was said last in each: by her, by Ada, and Pia named.
        try await ada.joinCall(in: wheel)
        try await ada.send("The kiln is mended", to: oldNews)
        try await pia.send("Buy more clay", to: notes)
        try await ada.send("Firing on Friday", to: kiln)
        try await ada.send("Bring your own glaze", to: kiln)
        try await ada.send("Pia Vermeer, the wheel is free",
                           html: "<a href=\"https://matrix.to/#/\(pia.userId)\">Pia Vermeer</a>, the wheel is free",
                           mentioning: [pia.userId], to: wheel)
        try await ada.send("See you at the wheel?", to: direct)

        signIn(lab, "pia\(run)", "pia-secret-1")
        let width = app.windows.firstMatch.frame.width
        // Left, and banned from, once the app has the rooms: so that it has them as left (a
        // new device is not told of the rooms its account left before it).
        XCTAssertTrue(app.buttons["room Kiln club"].waitForExistence(timeout: 60), "the list")
        try await pia.leave(oldStudio)
        try await ada.ban(pia.userId, from: noisy)

        // Each kind of row in the timeline and the expanded invitation. (What is
        // further down comes into the list's view as it is reached: a list holds only the
        // rows it shows.)
        let kilns = app.buttons["room Kiln club"]
        let wheels = app.buttons["room Wheel room"]
        expandSection("Invites")
        let invitation = element("invitation Glaze swap")
        XCTAssertTrue(app.buttons["accept Glaze swap"].waitForExistence(timeout: 60), "the invitation")
        // (How much is unread is the server's count: Synapse and asaroton count apart.)
        wait(kilns, says: " unread", "what waits in a favourite", seconds: 60)
        wait(wheels, says: " unread", "where she was named", seconds: 60)
        wait(wheels, says: "A call is going on", "the call going on there")
        XCTAssertTrue(app.buttons["space Pottery club"].waitForExistence(timeout: 30), "the space above the list")
        settle()
        shot("rooms-list")
        // An invitation says who sent it by name and, under that, by Matrix ID: a third line,
        // taller than two by a line of the typeface chosen (as a public room with its topic).
        let invited = invitation.frame.height
        note("an invitation, with who sent it by Matrix ID: \(invited) high")
        XCTAssertTrue(invited > 73 && invited < 90, "an invitation, of three lines, is \(invited) high")
        XCTAssertTrue(invitation.label.contains(ada.userId), "who sent the invitation, by Matrix ID: \(invitation.label)")
        row(kilns, high: 72, "a favourite with something to read")
        // (A call and the badge side by side under the time: still two lines high.)
        row(wheels, high: 72, "a room with a call going on and something to read")
        // The pictures 16 from the edge, the words 16 after them; the time and the badges
        // 16 from the other edge; the headers' folds in line with the pictures, their
        // titles 8 after a fold of 20.
        drawing(in: kilns, at: 16, "a room's picture")
        words(in: kilns, past: 58, at: 72, "a room")
        // (Its picture at the top of its three lines: looked for across the picture's middle,
        // 8 points down and 20 more.)
        drawing(in: invitation, at: 16, down: 28, "an invitation's picture")
        words(in: invitation, past: 58, at: 72, "an invitation")
        // Its answers under its words: Decline, bordered (not danger: the room can invite
        // again), then Accept, filled, ending the line 16 from the edge; before them the dots
        // of the menu with the others.
        let decline = app.buttons["decline Glaze swap"]
        answers(decline, then: app.buttons["accept Glaze swap"], endsAt: width - 16, "an invitation's answers")
        notRed(decline, "declining an invitation")
        looks(ownGround(decline) != nil, "declining an invitation: a button, on a ground of its own")
        let more = app.buttons["invitation-more Glaze swap"]
        looks(more.exists && more.frame.maxX <= decline.frame.minX && abs(more.frame.midY - decline.frame.midY) < 2, "the dots before them, on their line: \(more.frame), \(decline.frame)")
        ends(band(kilns, 0.25...0.42), at: width - 16, "a room's time")
        ends(band(kilns, 0.6...0.72), at: width - 16, "a room's badge")
        ends(band(wheels, 0.6...0.72), at: width - 16, "a room's call and badge")
        let invites = element("section-Invites")
        row(invites, high: 44, "the expanded invitations header")
        header("Invites", invites, at: 44)
        invites.tap()
        XCTAssertTrue(invitation.waitForNonExistence(timeout: 30))
        XCTAssertTrue(showing("Invites (1)").exists)
        settle()
        shot("rooms-folded")
        row(invites, high: 44, "the compact invitations header")
        header("Invites (1)", invites, at: 44)
        let adas = app.buttons["room Ada Vermeer"]
        XCTAssertTrue(adas.waitForExistence(timeout: 30))
        wait(adas, says: " unread", "what waits in the direct conversation")
        row(adas, high: 72, "a conversation with someone")
        ends(band(adas, 0.6...0.72), at: width - 16, "the badge of the direct conversation")

        // At the list's end: what was put aside, and the way to the rooms left, each with
        // what can be done about it.
        let away = app.buttons["rooms-left"]
        for _ in 0..<4 where !(away.exists && away.isHittable) { app.swipeUp() }
        XCTAssertTrue(away.waitForExistence(timeout: 30), "the way to the rooms left")
        settle()
        shot("rooms-list-end")
        let aside = element("section-Low priority")
        try await eventually("the compact low-priority header counts unread messages") {
            (aside.value as? String ?? "").hasSuffix(" unread")
        }
        ends(band(aside, 0.4...0.75), at: width - 16, "the compact header's badge")
        expandSection("Low priority")
        row(app.buttons["room Old news"], high: 72, "a room put aside")
        row(app.buttons["room Notes"], high: 72, "a room of her own, read")
        // Its time where one with a badge under it stands: on the line of the name.
        settle()
        ends(band(app.buttons["room Notes"], 0.25...0.42), at: width - 16, "the time of a room read")
        for _ in 0..<4 where !away.exists || !away.isHittable { app.swipeUp() }
        let studio = element("left-room Old studio")
        tap(away, until: app.buttons["forget Old studio"], "the rooms left")
        XCTAssertTrue(app.buttons["forget Noisy corner"].waitForExistence(timeout: 30), "the room she was banned from")
        settle()
        shot("rooms-left")
        let sheet = drawn(app.navigationBars["Rooms you left"])
        row(studio, high: 48 * sheet.scale, "a room left, in a sheet")
        // (A picture of 36, then 16.)
        drawing(in: studio, at: sheet.edge + 16 * sheet.scale, "a room left's picture")
        words(in: studio, past: sheet.edge + 54 * sheet.scale, at: sheet.edge + 68 * sheet.scale, "a room left")
        // What can be done about it: Forget, in red words (never a red ground), then Join
        // again, filled, ending the row 16 from its edge.
        let forget = app.buttons["forget Old studio"]
        answers(forget, then: app.buttons["join-again Old studio"], endsAt: element("left Old studio").frame.maxX - 16 * sheet.scale,
                "a room left's answers")
        redWords(forget, "forgetting a room left")
        redWords(app.buttons["forget Noisy corner"], "forgetting a room one was banned from")
        app.buttons["close"].tap()
        XCTAssertTrue(studio.waitForNonExistence(timeout: 30), "the rooms left, closed")
        for _ in 0..<4 where !(kilns.exists && kilns.isHittable) { app.swipeDown() }

        let filter = roomFilter("Unread")
        for _ in 0..<4 where !filter.exists || !filter.isHittable { app.swipeDown() }
        chooseRoomFilter("Mentions")
        XCTAssertTrue(wheels.waitForExistence(timeout: 30), "the room whose last message mentions Pia")
        XCTAssertFalse(kilns.exists || adas.exists)
        chooseRoomFilter("Favourites")
        XCTAssertTrue(wheels.waitForExistence(timeout: 30))
        XCTAssertFalse(kilns.exists, "a favourite without a mention stays out")
        chooseRoomFilter("Mentions", selected: false)
        XCTAssertTrue(kilns.waitForExistence(timeout: 30) && wheels.exists)
        row(kilns, high: 72, "a room in the filtered timeline")
        chooseRoomFilter("Rooms")
        XCTAssertTrue(roomFilter("Favourites").isSelected)
        clearRoomFilters()
        XCTAssertTrue(adas.waitForExistence(timeout: 30), "a DM outside both choices returns")

        // The search's conversations, as the list has them; among them one in which nothing
        // was said yet, as tall as the others.
        tap(app.buttons["search-open"], until: element("search"), "the search")
        write("a", in: "search")
        let rakus = app.buttons["chat Raku"]
        let share = app.buttons["chat Kiln share"]
        XCTAssertTrue(rakus.waitForExistence(timeout: 30), "a room found")
        XCTAssertTrue(share.waitForExistence(timeout: 30), "a room with nothing said in it, found")
        XCTAssertTrue(app.buttons["accept Glaze swap"].waitForExistence(timeout: 30), "the invitation found")
        settle()
        shot("rooms-search")
        row(rakus, high: 72, "a conversation found")
        row(share, high: 72, "a conversation found with nothing said in it")
        drawing(in: rakus, at: 16, "a conversation found's picture")
        words(in: rakus, past: 58, at: 72, "a conversation found")
        back()

        // The rooms the server lists: one to join, one she is in. (Where the server lists
        // them: the lab's Synapse does not.)
        if try await pia.listsPublicRooms(run) {
            start("join")
            // (And the keyboard away: the rows under it are measured as far as they show.)
            write("\(run)\n", in: "join-sought")
            let clay = element("public Clay swap")
            let mine = element("public Kiln share")
            XCTAssertTrue(clay.waitForExistence(timeout: 30), "a public room to join")
            XCTAssertTrue(mine.waitForExistence(timeout: 30), "a public room she is in")
            settle()
            shot("rooms-directory")
            row(mine, high: 72, "a public room without a topic")
            // With its topic, a third line: taller than two, by a line of the typeface chosen
            // (75 points in the app's own, 82 in the system's; 84 on Android).
            let three = clay.frame.height
            note("a public room with a topic: \(three) high")
            XCTAssertTrue(three > 73 && three < 90, "a public room with a topic, of three lines, is \(three) high")
            let field = element("join-sought").frame.minX
            // (Looked for from inside the card, before the row's own frame, which begins with
            // the picture.)
            drawing(in: mine, at: field, from: field - 10, "a public room's picture, under the field's words")
            words(in: mine, past: field + 42, at: field + 56, "a public room")
            element("cancel").tap()
            XCTAssertTrue(app.buttons["start"].waitForExistence(timeout: 30), "the room list again")
        } else {
            note("the server lists no public rooms: their list is not looked at")
        }

        // Last, a space chosen: its rooms, and the one still to join.
        let pottery = app.buttons["space Pottery club"]
        for _ in 0..<4 where !pottery.exists || !pottery.isHittable { app.swipeDown() }
        XCTAssertTrue(pottery.isHittable, "the space picker is visible")
        // (Chosen, a second touch would show the space closely: so until it is chosen, not longer.)
        tap(pottery, until: app.buttons["space-info"], "the space, chosen")
        XCTAssertTrue(app.buttons["join Throwing"].waitForExistence(timeout: 60), "the space's room to join")
        XCTAssertTrue(app.buttons["room Raku"].waitForExistence(timeout: 30), "the space's room she is in")
        settle()
        shot("rooms-space")
        let throwings = element("space-room Throwing")
        row(throwings, high: 72, "a room of the space to join")
        drawing(in: throwings, at: 16, "the picture of a room of the space to join")
        words(in: throwings, past: 58, at: 72, "a room of the space to join")
        header("More in this space", element("section-More in this space"))
        app.buttons["space-all"].tap()
        XCTAssertTrue(wheels.waitForExistence(timeout: 30), "the whole list")
    }

    /// A notice over the list that can be said no to: "Not now" in plain words before what it
    /// offers, which ends the line, as on Android and the web (it was a cross after it). Said
    /// no to, it goes.
    func testANoticeOverTheListIsAnsweredNotNowOrWhatItOffers() async throws {
        let lab = try Lab()
        let me = "ivy\(Lab.run)"
        try await lab.register(me, "ivy-secret-1")
        // (A build that can be woken offers notifications over the list: told where it would
        // be woken, a place that wakes nobody.)
        app.launchArguments += ["--push-gateway", "https://push.invalid/_matrix/push/v1/notify",
                                "--push-token", String(repeating: "c3", count: 32)]
        signIn(lab, me, "ivy-secret-1")
        let turnOn = app.buttons["notice Turn on"]
        XCTAssertTrue(turnOn.waitForExistence(timeout: 60), "the notice that offers notifications")
        let notNow = app.buttons["dismiss Turn on"]
        XCTAssertTrue(notNow.waitForExistence(timeout: 10), "the way to say no to it")
        settle()
        shot("rooms-notice")
        looks(notNow.label == "Not now", "saying no to it, in words: \(notNow.label)")
        answers(notNow, then: turnOn, "the notice's answers")
        notRed(notNow, "saying no to the notice")
        looks(ownGround(notNow) == nil, "saying no to the notice: words, without a ground")
        // (Words too, in the accent: a banner's actions are text buttons, design step 7's Q1.)
        looks(ownGround(turnOn) == nil, "what the notice offers: words, without a ground")
        for _ in 0..<3 where notNow.exists {
            notNowToSavingThePassword(seconds: 0)
            notNow.tap()
            if turnOn.waitForNonExistence(timeout: 5) { break }
        }
        XCTAssertFalse(turnOn.exists, "the notice, said no to")
    }

    // The rooms, the search and a room's pages in the theme's roles (design step 9c),
    // pictured in light, dark and black as `step9c-<what>-<look>`, before and after.

    /// The room list and what opens from it, in each look: the list while it is empty; the
    /// list with its sections, a badge that names her, an invitation, a room she asked to
    /// join and a space; the space chosen; the rooms left; the search's conversations and its
    /// messages (a word found, marked); a new room's sheet with someone to invite; a new
    /// conversation's with someone found; a room by its address, before it is joined, and the
    /// rooms a server lists; the room she asked to join; and a link to a room, before it is
    /// joined. The line under a conversation's name in the quiet role (Theme's
    /// on-surface-variant, as Android's), not iOS's paler grey.
    func testTheRoomsAndTheSearchInEachLook() async throws {
        // (Every look pictured, even where something before it was not as it should be.)
        continueAfterFailure = true
        let lab = try Lab()
        let run = Lab.run
        let pia = try await lab.register("pia\(run)", "pia-secret-1", signedIn: true)
        try await pia.giveName("Pia Vermeer")
        let ada = try await lab.register("ada\(run)", "ada-secret-1", signedIn: true)
        try await ada.giveName("Ada Vermeer")
        try await ada.setPicture(pngOf(blue.ui, width: 96, height: 96), mime: "image/png")

        // Her list while she is in no room yet.
        signIn(lab, "pia\(run)", "pia-secret-1")
        let none = element("rooms-none")
        XCTAssertTrue(none.waitForExistence(timeout: 60), "the list, empty")
        for look in ["light", "dark", "black"] {
            startAgain(in: look)
            XCTAssertTrue(none.waitForExistence(timeout: 60), "\(look): the list, empty")
            settle()
            shot("step9c-rooms-empty-\(look)")
        }

        // Then her rooms: an invitation; Ada's room, where she is named; a room of her own,
        // to leave; a space with a room she is in and one to join, which the server lists; a
        // room the server lists with its topic; one she asked to join; and a link to the
        // public room, said in Ada's.
        _ = try await ada.createRoom(named: "Glaze swap", invite: [pia.userId])
        let kiln = try await ada.createRoom(named: "Kiln club", invite: [pia.userId], topic: "Firing on Fridays")
        let studio = try await pia.createRoom(named: "Old studio", invite: [])
        let raku = try await ada.createRoom(named: "Raku", invite: [pia.userId])
        let throwing = try await ada.createPublicRoom(named: "Throwing", alias: "throwing-\(run)")
        let space = try await ada.createSpace(named: "Pottery club", invite: [pia.userId], children: [raku, throwing])
        _ = try await ada.createListedRoom(named: "Clay swap", alias: "clay-swap-\(run)", topic: "Buckets of leftover clay")
        let glazers = try await ada.createAskingRoom(named: "Glazers", alias: "glazers-\(run)")
        for room in [kiln, raku, space] { try await pia.join(room) }
        try await pia.ask(toJoin: glazers, saying: "I bring my own glaze")
        try await ada.send("the kiln is warm", to: kiln)
        let link = "https://matrix.to/#/%23throwing-\(run):\(ada.server)"
        try await ada.send(link, to: kiln)
        try await ada.send("Pia Vermeer, the kiln is yours",
                           html: "<a href=\"https://matrix.to/#/\(pia.userId)\">Pia Vermeer</a>, the kiln is yours",
                           mentioning: [pia.userId], to: kiln)
        let kilns = app.buttons["room Kiln club"]
        XCTAssertTrue(kilns.waitForExistence(timeout: 60), "her rooms")
        // Left once the app has the room: so that it has it as left.
        let studioRow = app.buttons["room Old studio"]
        XCTAssertTrue(studioRow.waitForExistence(timeout: 60), "the room to leave")
        try await pia.leave(studio)
        // Old studio is the first room Pia left. Let this app see the move before relaunch.
        guard studioRow.waitForNonExistence(timeout: 60) else {
            XCTFail("Old studio is still in Pia's room list before relaunch")
            return
        }
        let leftRooms = app.buttons["rooms-left"]
        for _ in 0..<4 where !leftRooms.exists { app.swipeUp() }
        guard leftRooms.waitForExistence(timeout: 60) else {
            XCTFail("Pia's list does not show the rooms she left before relaunch")
            return
        }
        let lists = try await pia.listsPublicRooms(run)

        for look in ["light", "dark", "black"] {
            startAgain(in: look)
            // The list: its sections, a badge that names her, an invitation, the room asked
            // to join, the space over it.
            XCTAssertTrue(kilns.waitForExistence(timeout: 60), "\(look): the list")
            expandSection("Invites")
            XCTAssertTrue(app.buttons["accept Glaze swap"].waitForExistence(timeout: 60), "\(look): the invitation")
            XCTAssertTrue(app.buttons["space Pottery club"].waitForExistence(timeout: 30), "\(look): the space over the list")
            wait(kilns, says: "the kiln is yours", "\(look): what was said last", seconds: 60)
            settle()
            shot("step9c-rooms-\(look)")
            checkRoomAnswer("accept Glaze swap", label: "Accept: Glaze swap")

            // The space chosen: its rooms, and the one to join.
            tap(app.buttons["space Pottery club"], until: app.buttons["space-info"], "\(look): the space, chosen")
            XCTAssertTrue(app.buttons["join Throwing"].waitForExistence(timeout: 60), "\(look): the space's room to join")
            settle()
            shot("step9c-rooms-space-\(look)")
            checkRoomAnswer("join Throwing", label: "Join: Throwing")
            app.buttons["space-all"].tap()
            XCTAssertTrue(kilns.waitForExistence(timeout: 30), "\(look): the whole list again")

            // The rooms left, from the list's end.
            let away = app.buttons["rooms-left"]
            for _ in 0..<4 where !(away.exists && away.isHittable) { app.swipeUp() }
            tap(away, until: app.buttons["forget Old studio"], "\(look): the rooms left")
            settle()
            shot("step9c-rooms-left-\(look)")
            checkRoomAnswer("join-again Old studio", label: "Join again: Old studio")
            app.buttons["close"].tap()
            XCTAssertTrue(app.buttons["forget Old studio"].waitForNonExistence(timeout: 30), "\(look): the rooms left, closed")
            for _ in 0..<4 where !(kilns.exists && kilns.isHittable) { app.swipeDown() }

            // The search: its conversations, then its messages, a word found and marked.
            tap(app.buttons["search-open"], until: element("search"), "\(look): the search")
            enterWithKeyboard("kiln\n", in: element("search"))
            XCTAssertTrue(app.buttons["chat Kiln club"].waitForExistence(timeout: 30), "\(look): the room found")
            settle()
            shot("step9c-search-rooms-\(look)")
            app.segmentedControls["search-tabs"].buttons["Messages"].tap()
            let hit = app.descendants(matching: .any)
                .matching(NSPredicate(format: "identifier == 'hit' AND label CONTAINS %@", "the kiln is warm")).firstMatch
            XCTAssertTrue(hit.waitForExistence(timeout: 30), "\(look): the message found")
            settle()
            shot("step9c-search-messages-\(look)")
            back()

            // A new room, with Ada to invite.
            start("room")
            XCTAssertTrue(element("room-name").waitForExistence(timeout: 30), "\(look): a new room's sheet")
            write(ada.userId, in: "people")
            tap(found("Ada Vermeer"), until: element("invited Ada Vermeer"), "\(look): Ada, to invite")
            settle()
            shot("step9c-new-room-\(look)")
            element("cancel").tap()
            XCTAssertTrue(app.buttons["start"].waitForExistence(timeout: 30), "\(look): the list again")

            // A new conversation, with Ada found.
            start("person")
            write(ada.userId, in: "people")
            _ = found("Ada Vermeer")
            settle()
            shot("step9c-new-chat-\(look)")
            element("cancel").tap()
            XCTAssertTrue(app.buttons["start"].waitForExistence(timeout: 30), "\(look): the list again")

            // A room by its address, before it is joined; and the rooms the server lists
            // (where it lists them: the lab's Synapse does not).
            start("join")
            write("#throwing-\(run):\(ada.server)", in: "join-sought")
            XCTAssertTrue(element("room-preview").waitForExistence(timeout: 30), "\(look): what the room is")
            XCTAssertTrue(app.buttons["join-address"].waitForExistence(timeout: 30), "\(look): the way to join it")
            settle()
            shot("step9c-join-address-\(look)")
            element("cancel").tap()
            XCTAssertTrue(app.buttons["start"].waitForExistence(timeout: 30), "\(look): the list again")
            if lists {
                start("join")
                write("\(run)\n", in: "join-sought")
                XCTAssertTrue(element("public Clay swap").waitForExistence(timeout: 30), "\(look): a room the server lists")
                settle()
                shot("step9c-directory-\(look)")
                checkDirectoryJoins(in: look)
                element("cancel").tap()
                XCTAssertTrue(app.buttons["start"].waitForExistence(timeout: 30), "\(look): the list again")
            }

            // The room she asked to join.
            let asked = app.buttons["room Glazers"]
            for _ in 0..<4 where !(asked.exists && asked.isHittable) { app.swipeUp() }
            tap(asked, until: element("asked-to-join"), "\(look): the room she asked to join")
            settle()
            shot("step9c-asked-to-join-\(look)")
            back()
            for _ in 0..<4 where !(kilns.exists && kilns.isHittable) { app.swipeDown() }

            // A link to the public room, before it is joined; and the bar over the
            // conversation, the line under its name in the quiet role.
            tap(kilns, until: message(link), "\(look): Ada's room")
            let title = app.buttons["room-title"]
            XCTAssertTrue(title.waitForExistence(timeout: 30), "\(look): the bar over the conversation")
            settle()
            // (Past the room's picture, 32 and 10 after it; under the name.)
            let frame = title.frame
            quietWords(in: CGRect(x: frame.minX + 44, y: frame.minY + frame.height * 0.6, width: frame.width - 44, height: frame.height * 0.4),
                       look, "\(look): the line under the room's name")
            for spot in [CGVector(dx: 0.5, dy: 0.5), CGVector(dx: 0.8, dy: 0.5)] where !element("link-leads").exists {
                notNowToSavingThePassword(seconds: 0)
                message(link).coordinate(withNormalizedOffset: spot).tap()
                _ = element("link-leads").waitForExistence(timeout: 10)
            }
            XCTAssertTrue(element("room-preview").waitForExistence(timeout: 30), "\(look): the room the link leads to")
            settle()
            shot("step9c-join-link-\(look)")
            element("link-cancel").tap()
            XCTAssertTrue(element("link-leads").waitForNonExistence(timeout: 15), "\(look): the link's sheet, gone")
            back()
        }
    }

    /// The three named answers have room-specific identifiers and spoken labels.
    private func checkRoomAnswer(_ id: String, label: String) {
        guard auditing else { return }
        let matches = app.buttons.matching(identifier: id)
        guard matches.count == 1, matches.element.identifier == id, matches.element.label == label else {
            XCTFail("Expected one \(label) button")
            return
        }
        checkPrimaryLabel(id)
    }

    /// The directory has several buttons called Join. Measure each inside its own row.
    private func checkDirectoryJoins(in look: String) {
        guard auditing else { return }
        var previous: CGRect?
        for room in ["Throwing", "Clay swap"] {
            let id = "public \(room)"
            let rows = app.descendants(matching: .any).matching(identifier: id).allElementsBoundByIndex
                .filter { $0.elementType != .button && $0.identifier == id && $0.buttons.count == 1 }
            guard rows.count == 1, let row = rows.first else {
                XCTFail("\(look) expected one directory row with a button for \(room)")
                return
            }
            let join = row.buttons.element
            let frame = join.frame
            guard join.label == "Join", join.isEnabled, join.isHittable, !frame.isEmpty,
                  row.frame.contains(frame), app.windows.firstMatch.frame.contains(frame),
                  previous?.intersects(frame) != true else {
                XCTFail("\(look) expected a distinct active Join inside \(room)")
                return
            }
            let scene = AuditScene(app, XCUIScreen.main.screenshot())
            guard join.frame == frame, let ratio = scene.buttonLabelContrast(in: frame) else {
                XCTFail("\(look) could not measure Join for \(room)")
                return
            }
            note("\(look) directory Join \(room) label contrast \(String(format: "%.2f", ratio)):1")
            XCTAssertGreaterThanOrEqual(ratio, 4.5, "\(look) directory Join \(room)")
            previous = frame
        }
    }

    /// The app started again in `look` (light, dark or black), still signed in, at the room
    /// list (`startAgain` of the tests of rooms' pages, ListLook.swift).
    private func startAgain(in look: String) {
        app.terminate()
        app.launchArguments = ["--mute", "-brightness", look]
        app.launch()
        XCTAssertTrue(app.navigationBars.firstMatch.waitForExistence(timeout: 60), "the room list, in \(look)")
        // (The app opens again the conversation that was open: back to the list from it.)
        if app.buttons["room-title"].waitForExistence(timeout: 5) {
            back()
            _ = app.buttons["room-title"].waitForNonExistence(timeout: 10)
        }
    }

    /// Ada's picture: a square of one colour.
    private let blue = Colour(red: 0, green: 71, blue: 171)

    /// The lines across the part of `element` from `part` of its height down, in points from
    /// the screen's top.
    private func band(_ element: XCUIElement, _ part: ClosedRange<CGFloat>) -> [CGFloat] {
        let frame = element.frame
        return stride(from: frame.minY + frame.height * part.lowerBound, through: frame.minY + frame.height * part.upperBound, by: 1).map { $0 }
    }

    /// That what is drawn along `lines` (a time, a badge) ends `at` points from the screen's
    /// left edge, to within two (a letter's own room after it).
    private func ends(_ lines: [CGFloat], at: CGFloat, _ what: String, file: StaticString = #filePath, line: UInt = #line) {
        let end = lastDrawn(along: lines)
        note("\(what) ends at \(end ?? -1), where \(at) was looked for")
        XCTAssertEqual(end ?? -1, at, accuracy: 2, "\(what) ends at \(end ?? -1), not \(at)", file: file, line: line)
    }

    /// Chooses `kind` from the "+" over the room list.
    private func start(_ kind: String) {
        let plus = app.buttons["start"]
        XCTAssertTrue(plus.waitForExistence(timeout: 30), "the + over the rooms")
        let choice = app.buttons["start-\(kind)"]
        tap(plus, until: choice, "what the + starts")
        choice.tap()
    }
}

extension AppTest {
    /// That the quiet words in `rect` (in points from the screen's top left) are in the
    /// theme's on-surface-variant, as on Android and the web (design step 9c): #474747 by
    /// day, #C6C6C6 by night, where iOS's secondary grey is some #8A8A8E by day and #8D8D93
    /// by night. Their ink as dark as the role's by day, as light by night (the middle of a
    /// letter; its edges are lighter by day and darker by night). In light, dark or black.
    func quietWords(in rect: CGRect, _ look: String, _ what: String, file: StaticString = #filePath, line: UInt = #line) {
        let day = look == "light"
        var seen: (low: Int, high: Int)?
        let holds = anyPixel(in: rect) { colour in
            let low = min(colour.red, colour.green, colour.blue)
            let high = max(colour.red, colour.green, colour.blue)
            // (The darkest by day, the lightest by night, that is no ground: noted.)
            if day ? high < 0xF0 && high < (seen?.high ?? 0x100) : low > 0x20 && low > (seen?.low ?? -1) && high < 0xF0 {
                seen = (low, high)
            }
            return day ? high < 0x60 : low > 0xB0 && high < 0xDC
        }
        note("\(what): its ink at \(seen.map { "\($0.low)-\($0.high)" } ?? "none") (\(look))")
        XCTAssertTrue(holds, "\(what): in the quiet role (its ink at \(seen.map { "\($0.low)-\($0.high)" } ?? "none"))",
                      file: file, line: line)
    }
}

private func escaped(_ text: String) -> String {
    text.addingPercentEncoding(withAllowedCharacters: .alphanumerics.union(CharacterSet(charactersIn: "-._~")))!
}

private extension Someone {
    /// Gives this account a name to be shown by.
    func giveName(_ name: String) async throws {
        _ = try await lab.call("PUT", "/_matrix/client/v3/profile/\(escaped(userId))/displayname", ["displayname": name], token: token)
    }

    /// Leaves a room.
    func leave(_ roomId: String) async throws {
        _ = try await lab.call("POST", "/_matrix/client/v3/rooms/\(escaped(roomId))/leave", [:], token: token)
    }

    /// Makes a room anyone may find and join, listed by the server at `#alias:server`, with
    /// a topic.
    func createListedRoom(named name: String, alias: String, topic: String) async throws -> String {
        let answer = try await lab.call("POST", "/_matrix/client/v3/createRoom", [
            "name": name, "preset": "public_chat", "room_alias_name": alias, "visibility": "public", "topic": topic,
        ], token: token)
        return answer["room_id"] as! String
    }

    /// Makes a room that anyone may ask to join, at the address `#alias:server`.
    func createAskingRoom(named name: String, alias: String) async throws -> String {
        let answer = try await lab.call("POST", "/_matrix/client/v3/createRoom", [
            "name": name, "preset": "private_chat", "room_alias_name": alias,
            "initial_state": [["type": "m.room.join_rules", "state_key": "", "content": ["join_rule": "knock"]]],
        ], token: token)
        return answer["room_id"] as! String
    }

    /// Asks to join a room, saying why.
    func ask(toJoin roomId: String, saying reason: String) async throws {
        _ = try await lab.call("POST", "/_matrix/client/v3/knock/\(escaped(roomId))", ["reason": reason], token: token)
    }

    /// Whether the server lists the rooms that `sought` finds: a Synapse lets nobody but its
    /// admins publish a room there unless it is told otherwise, and the lab's is not. (Asked
    /// a few times: a server may take a moment to list a new room.)
    func listsPublicRooms(_ sought: String) async throws -> Bool {
        for _ in 0..<10 {
            let answer = try? await lab.call("POST", "/_matrix/client/v3/publicRooms",
                                             ["limit": 5, "filter": ["generic_search_term": sought]], token: token)
            if !((answer?["chunk"] as? [Any]) ?? []).isEmpty { return true }
            try await Task.sleep(for: .milliseconds(300))
        }
        return false
    }
}
