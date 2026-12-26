import XCTest

/// The rows of people, wherever they are listed, as Android's PeopleTest has them: a room's
/// members in their groups, the pickers (a new conversation, those invited to a new room, an
/// invitation, a search's sender), who to name, where to forward to, who read and who
/// reacted, who asks to join, the other accounts. Each is kept as a picture (`people-…`), and
/// its rows are measured (ListRow.swift): someone with their address is a row of two lines
/// (72 points), a name alone in a sheet a compact one (48); a list of its own has its
/// pictures and headers 16 points in, and in a form a row's picture stands where the field's
/// words begin. (Where a picture begins is found in a picture of the screen, by its colour:
/// to VoiceOver, and so to XCTest, a row is one thing, and in a form it is the whole of its
/// card's row.) What was measured is written beside the pictures, in sizes.txt.
final class PeopleTests: RoomTest {
    func testPeopleOnARoomsPageAndInThePickers() async throws {
        let lab = try Lab()
        let run = Lab.run
        let pia = try await lab.register("pia\(run)", "pia-secret-1", signedIn: true)
        let ada = try await named(lab, "ada", "Ada Vermeer", picture: blue)
        let bas = try await named(lab, "bas", "Bas Vermeer")
        let cor = try await named(lab, "cor", "Cor Vermeer", picture: orange)
        let dirk = try await lab.register("dirk\(run)", "dirk-secret-1")
        let eve = try await lab.register("eve\(run)", "eve-secret-1")
        let fay = try await named(lab, "fay", nil, picture: purple)
        let (kiln, notes) = ("Kiln club \(run)", "Notes \(run)")
        let kilnId = try await pia.createRoom(named: kiln, invite: [ada.userId, bas.userId, cor.userId, dirk.userId])
        _ = try await pia.createRoom(named: notes, invite: [])
        for one in [ada, bas, cor] { try await one.join(kilnId) }
        try await pia.setPower(of: bas.userId, to: 50, in: kilnId)
        try await pia.ban(eve.userId, saying: "never fired a pot", in: kilnId)
        let said = "The kiln is at 1200 degrees"
        try await pia.send(said, to: kilnId)

        signIn(lab, "pia\(run)", "pia-secret-1")
        touch(app.buttons["room \(kiln)"], until: message(said), "the conversation")

        // Who to name, as a name is begun with @: each with their address.
        let composer = element("composer")
        composer.tap()
        composer.typeText("@Ver")
        let cors = element("person Cor Vermeer")
        XCTAssertTrue(cors.waitForExistence(timeout: 30), "those that could be named")
        settle()
        shot("people-mention")
        row(cors, high: 72, "who to name")
        picture(in: cors, of: orange, at: 16, "Cor's picture among who to name")
        composer.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: 4))
        XCTAssertTrue(cors.waitForNonExistence(timeout: 15), "nobody to name")

        // Where a message is forwarded to: one, and those chosen.
        press(message(said), until: element("action-forward"), "sending on offered")
        element("action-forward").tap()
        let there = element("forward-to \(notes)")
        XCTAssertTrue(there.waitForExistence(timeout: 15), "the conversations to send it on to")
        settle()
        shot("people-forward")
        row(there, high: 48 * drawn(app.navigationBars["Forward to"]).scale, "a room to forward to")
        element("forward-cancel").tap()
        XCTAssertTrue(there.waitForNonExistence(timeout: 15), "the choice, gone")
        press(message(said), until: element("action-select"), "choosing offered")
        element("action-select").tap()
        tap(element("forward-chosen"), until: there, "where to forward those chosen")
        settle()
        shot("people-forward-chosen")
        row(there, high: 48 * drawn(app.navigationBars["Forward to"]).scale, "a room to forward those chosen to")
        element("forward-cancel").tap()
        XCTAssertTrue(there.waitForNonExistence(timeout: 15), "the choice, gone")
        element("choosing-cancel").tap()
        XCTAssertTrue(composer.waitForExistence(timeout: 15), "the box again")

        // A search's sender, found by the name of their account (see the new conversation's,
        // below).
        tap(app.buttons["room-search"], until: element("search"), "the search of this conversation")
        let box = element("search")
        box.tap()
        box.typeText("kiln\n")
        touch(element("search-from"), until: element("people"), "from whom")
        write("cor\(run)", in: "people")
        let sender = found("Cor Vermeer")
        settle()
        shot("people-from-whom")
        row(sender, high: 72, "a sender found")
        picture(in: sender, of: orange, at: element("people").frame.minX, "Cor's picture, under the field")
        element("cancel").tap()
        XCTAssertTrue(sender.waitForNonExistence(timeout: 15), "the choice, gone")
        back()
        XCTAssertTrue(composer.waitForExistence(timeout: 30), "the conversation again")

        // The room's people, in their groups.
        touch(app.buttons["room-title"], until: element("people-row"), "the room's info")
        touch(element("people-row"), until: element("people-search"), "the room's people")
        for group in ["Admins (1)", "Moderators (1)", "Members (2)", "Invited (1)", "Banned (1)"] {
            XCTAssertTrue(showing(group).waitForExistence(timeout: 30), group)
        }
        settle()
        shot("people-members")
        let adas = element("member Ada Vermeer")
        row(adas, high: 72, "a member")
        picture(in: adas, of: blue, at: 16, "Ada's picture among the members")
        XCTAssertTrue(adas.label.contains(ada.userId), "her address in what is read out: \(adas.label)")
        row(element("member dirk\(run)"), high: 72, "one invited")
        row(element("banned eve\(run)"), high: 72, "one banned")
        XCTAssertTrue(element("banned eve\(run)").label.contains("never fired a pot"), "why Eve is banned, read out")
        header("Admins (1)")
        back()

        // Someone invited, found by their address.
        XCTAssertTrue(element("people-row").waitForExistence(timeout: 30), "the info again")
        // (Its field ready to type in, untouched, as the sheet comes.)
        touch(app.buttons["invite"], until: element("people"), "the invitation")
        writeAtOnce(fay.userId, in: "people")
        let fays = found("fay\(run)")
        settle()
        shot("people-invite")
        row(fays, high: 72, "one found to invite")
        picture(in: fays, of: purple, at: element("people").frame.minX, "Fay's picture, under the field")
        element("cancel").tap()
        XCTAssertTrue(fays.waitForNonExistence(timeout: 15), "the invitation, gone")
        back()
        XCTAssertTrue(composer.waitForExistence(timeout: 30), "the conversation again")
        back()

        // A conversation with someone, found by name. (By the name of their account: the lab
        // Synapse searches everyone it has, among them the Vermeers of earlier runs, and gives
        // the first eight.)
        start("person")
        write("cor\(run)", in: "people")
        let toCor = found("Cor Vermeer")
        settle()
        shot("people-new-chat")
        row(toCor, high: 72, "one found to talk to")
        picture(in: toCor, of: orange, at: element("people").frame.minX, "Cor's picture, under the field")
        element("cancel").tap()

        // Those invited as a room is made, and one more found.
        start("room")
        write("Glaze club", in: "room-name")
        for (account, name) in [("ada", "Ada Vermeer"), ("bas", "Bas Vermeer")] {
            write("\(account)\(run)", in: "people")
            tap(found(name), until: app.buttons["Do not invite \(name)"], "\(name) among those to invite")
        }
        write("cor\(run)", in: "people")
        let more = found("Cor Vermeer")
        app.swipeUp()
        settle()
        shot("people-inviting")
        let invited = element("invited Ada Vermeer")
        row(invited, high: 72, "one to be invited")
        picture(in: invited, of: blue, at: element("people").frame.minX, "Ada's picture, in line with the field's words")
        XCTAssertTrue(app.buttons["Do not invite Ada Vermeer"].isHittable, "the way not to invite her, a thing of its own")
        row(more, high: 72, "one more found")
        picture(in: more, of: orange, at: element("people").frame.minX, "Cor's picture, under the field")
        element("cancel").tap()
        XCTAssertTrue(app.buttons["start"].waitForExistence(timeout: 30), "the room list again")
    }

    func testWhoReadAndWhoReacted() async throws {
        let lab = try Lab()
        let run = Lab.run
        let pia = try await lab.register("pia\(run)", "pia-secret-1", signedIn: true)
        let ada = try await named(lab, "ada", "Ada Vermeer", picture: blue)
        let bas = try await named(lab, "bas", "Bas Vermeer")
        let cor = try await named(lab, "cor", "Cor Vermeer", picture: orange)
        let kiln = "Kiln club \(run)"
        let kilnId = try await pia.createRoom(named: kiln, invite: [ada.userId, bas.userId, cor.userId])
        for one in [ada, bas, cor] { try await one.join(kilnId) }
        let asked = "Lunch at one?"
        let lunch = try await ada.send(asked, to: kilnId)
        try await bas.react(to: lunch, with: "👍", in: kilnId)
        try await cor.react(to: lunch, with: "👍", in: kilnId)
        try await ada.react(to: lunch, with: "🎉", in: kilnId)
        try await bas.readUp(to: lunch, in: kilnId)
        // (Cor a moment after Bas: who read it last is listed first.)
        try await Task.sleep(nanoseconds: 1_100_000_000)
        try await cor.readUp(to: lunch, in: kilnId)

        signIn(lab, "pia\(run)", "pia-secret-1")
        touch(app.buttons["room \(kiln)"], until: message(asked), "the conversation")
        let thumbs = app.buttons.matching(NSPredicate(format: "identifier == 'reaction' AND label == %@", "👍 2")).firstMatch
        XCTAssertTrue(thumbs.waitForExistence(timeout: 60), "the reactions")
        let readers = app.buttons.matching(NSPredicate(format: "identifier == 'readers' AND label CONTAINS %@", "Cor Vermeer")).firstMatch
        XCTAssertTrue(readers.waitForExistence(timeout: 60), "who read it")

        // Who read it, in a sheet as who reacted is, after Element X's "Seen by" (asked
        // 2026-12-02): the latest first (Ada's own receipt is on her message from when she sent
        // it), each with their picture, their name, their address and when they read it: the
        // time alone today.
        // (Touched again where the first touch was not taken: seen once on the Mac, 2026-12-01.)
        let reader = app.buttons.matching(NSPredicate(format: "identifier == 'reader' AND label CONTAINS %@", "Cor Vermeer")).firstMatch
        tap(readers, until: reader, "the list of readers", timeout: 15)
        let listed = app.buttons.matching(identifier: "reader")
        XCTAssertTrue(listed.element(boundBy: 2).waitForExistence(timeout: 15), "the three who read it")
        settle()
        shot("people-readers")
        // (On iOS 26 a sheet half up stands clear of the screen's edges, drawn a little
        // smaller: 16 points in from its edge, as it is drawn.)
        let sheet = drawn(app.navigationBars["Read by"])
        let names = ["Cor Vermeer", "Bas Vermeer", "Ada Vermeer"]
        let readRows = listed.allElementsBoundByIndex.sorted { $0.frame.minY < $1.frame.minY }
        XCTAssertEqual(readRows.map { row in names.first { row.label.contains($0) } ?? row.label }, names, "the latest first")
        for (row, id) in zip(readRows, [cor.userId, bas.userId, ada.userId]) {
            XCTAssertTrue(row.label.contains(id), "\(row.label): the address")
            XCTAssertNotNil(row.label.range(of: #"\d{1,2}:\d{2}"#, options: .regularExpression), "\(row.label): when")
            XCTAssertFalse(row.label.contains("Yesterday"), "\(row.label): today")
        }
        row(reader, high: 72 * sheet.scale, "a reader")
        picture(in: reader, of: orange, at: sheet.edge + 16 * sheet.scale, "Cor's picture among the readers")
        // As high as its rows need, with room under them for the sheet's round corners (24),
        // as who reacted stands.
        let readList = app.collectionViews.matching(identifier: "readers-list").firstMatch
        let last = readRows.map(\.frame.maxY).max() ?? -1
        note("who read it, as it opens: drawn at \(sheet.scale), its list \(readList.frame), its rows to \(last)")
        XCTAssertEqual(readList.frame.maxY - last, 24 * sheet.scale, accuracy: 2, "the room under the readers")
        element("readers-close").tap()
        XCTAssertTrue(reader.waitForNonExistence(timeout: 15), "the readers, gone")

        // Who reacted, after a long press on a reaction, in a sheet (as in Slack): chips over it, "All" first with how many reactions there are, then each
        // reaction with how many gave it, in the message's order (its chips').
        let order = ["👍 2", "🎉 1"].sorted {
            app.buttons.matching(NSPredicate(format: "identifier == 'reaction' AND label == %@", $0)).firstMatch.frame.minX
                < app.buttons.matching(NSPredicate(format: "identifier == 'reaction' AND label == %@", $1)).firstMatch.frame.minX
        }
        let reacted = app.buttons.matching(NSPredicate(format: "identifier == 'reacted' AND label CONTAINS %@", "Cor Vermeer")).firstMatch
        press(thumbs, until: reacted, "who reacted, by name")
        settle()
        shot("people-reactions")
        func tabs() -> [XCUIElement] {
            app.buttons.matching(identifier: "reactions-tab").allElementsBoundByIndex.sorted { $0.frame.minX < $1.frame.minX }
        }
        // The sheet stands as high as "All" needs, its rows and room under them for its round
        // corners (24), and as high on every chip (asked 2026-12-01: it jumped between them):
        // its bar where it stood, its list as high, a shorter chip's rows at the top of it.
        let bar = app.navigationBars["Reactions"]
        let list = app.collectionViews.matching(identifier: "reactions-list").firstMatch
        XCTAssertTrue(list.waitForExistence(timeout: 15), "the list of who reacted")
        XCTAssertTrue(app.buttons.matching(identifier: "reacted").element(boundBy: 2).waitForExistence(timeout: 15), "three reactions")
        func top(_ identifier: String) -> CGFloat {
            app.buttons.matching(identifier: identifier).allElementsBoundByIndex.map(\.frame.minY).min() ?? -1
        }
        let opened = drawn(bar).scale
        let onAll = (bar: bar.frame.minY, list: list.frame, first: top("reacted"),
                     last: app.buttons.matching(identifier: "reacted").allElementsBoundByIndex.map(\.frame.maxY).max() ?? -1)
        note("who reacted, as it opens: drawn at \(opened), its bar at \(onAll.bar), its list \(onAll.list), All's rows from \(onAll.first) to \(onAll.last)")
        XCTAssertEqual(onAll.list.maxY - onAll.last, 24 * opened, accuracy: 2, "the room under All's rows")
        shot("reactions-height-all")
        func held(_ what: String, rows: String) {
            settle()
            note("who reacted, on \(what): its bar at \(bar.frame.minY), its list \(list.frame), its first row at \(top(rows))")
            XCTAssertEqual(bar.frame.minY, onAll.bar, accuracy: 1, "\(what): the sheet's bar")
            XCTAssertEqual(list.frame.height, onAll.list.height, accuracy: 1, "\(what): its list")
            XCTAssertEqual(top(rows), onAll.first, accuracy: 1, "\(what): its first row")
        }
        tabs().first { $0.label == "🎉 1" }!.tap()
        XCTAssertTrue(app.buttons.matching(NSPredicate(format: "identifier == 'reactor' AND label CONTAINS %@", ada.userId)).firstMatch
            .waitForExistence(timeout: 15), "who gave the party popper, as the sheet opened")
        held("the party popper's chip", rows: "reactor")
        shot("reactions-height-tab")
        tabs().first { $0.label == "👍 2" }!.tap()
        XCTAssertTrue(app.buttons.matching(NSPredicate(format: "identifier == 'reactor' AND label CONTAINS %@", bas.userId)).firstMatch
            .waitForExistence(timeout: 15), "who gave the thumb, as the sheet opened")
        held("the thumb's chip", rows: "reactor")
        tabs()[0].tap()
        XCTAssertTrue(reacted.waitForExistence(timeout: 15), "All again, as the sheet opened")
        held("All again", rows: "reacted")
        // (All the way up, where the sheet is drawn whole and not of glass, through which what
        // is under it shows: it is measured. Drawn up by its bar; a swipe on the bar was not
        // always taken, and half up the conversation under the glass counted as drawn.)
        let window = app.windows.firstMatch
        for _ in 0..<3 where drawn(bar).scale < 0.99 {
            bar.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5))
                .press(forDuration: 0.1, thenDragTo: window.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.02)))
            settle()
        }
        let reactions = drawn(bar)
        XCTAssertEqual(reactions.scale, 1, accuracy: 0.01, "the sheet, all the way up")
        let drawnUp = bar.frame.minY
        XCTAssertEqual(tabs().map(\.label), ["All 3"] + order, "the chips over who reacted")
        XCTAssertEqual(tabs().map(\.isSelected), [true, false, false], "All, chosen")

        // "All": a row of two lines for each reaction of each person, the reactions in the
        // chips' order: the reaction as large as a picture, where a picture stands, the
        // person's name, and under it what the reaction is called.
        let given = app.buttons.matching(identifier: "reacted")
        XCTAssertTrue(given.element(boundBy: 2).waitForExistence(timeout: 15), "three reactions")
        let rows = given.allElementsBoundByIndex.sorted { $0.frame.minY < $1.frame.minY }
        let called = ["👍 2": ["thumbs up", "thumbs up"], "🎉 1": ["party popper"]]
        XCTAssertEqual(rows.map { row in ["thumbs up", "party popper"].first { row.label.contains($0) } ?? row.label },
                       order.flatMap { called[$0]! }, "what each reaction is called, in the chips' order")
        for (name, reaction) in [("Bas Vermeer", "thumbs up"), ("Cor Vermeer", "thumbs up"), ("Ada Vermeer", "party popper")] {
            XCTAssertTrue(rows.contains { $0.label.contains(name) && $0.label.contains(reaction) }, "\(name), \(reaction): \(rows.map(\.label))")
        }
        let basThumb = rows.first { $0.label.contains("Bas Vermeer") }!
        row(basThumb, high: 72 * reactions.scale, "a reaction of someone's")
        let thumbDrawn = drawnAtStart(of: basThumb, scaled: reactions.scale)
        note("Bas's thumb drawn \(String(describing: thumbDrawn))")

        // A reaction's own chip: who gave it, each with their picture, name and address.
        tabs().first { $0.label == "👍 2" }!.tap()
        let corThumb = app.buttons.matching(NSPredicate(format: "identifier == 'reactor' AND label CONTAINS %@", cor.userId)).firstMatch
        XCTAssertTrue(corThumb.waitForExistence(timeout: 15), "who gave the thumb")
        settle()
        shot("people-reactions-thumb")
        XCTAssertTrue(tabs().first { $0.label == "👍 2" }!.isSelected, "the thumb, chosen")
        XCTAssertFalse(tabs()[0].isSelected, "All, no longer chosen")
        let reactors = app.buttons.matching(identifier: "reactor").allElementsBoundByIndex
        XCTAssertEqual(reactors.count, 2, "two gave the thumb")
        XCTAssertTrue(reactors.contains { $0.label.contains("Bas Vermeer") && $0.label.contains(bas.userId) }, "Bas, by name and address")
        row(corThumb, high: 72 * reactions.scale, "one who gave the thumb")
        picture(in: corThumb, of: orange, at: reactions.edge + 16 * reactions.scale, "Cor's picture, where the reactions stood")
        // The reaction drawn as large as a picture, where the picture stands.
        let corDrawn = drawnAtStart(of: corThumb, scaled: reactions.scale)
        note("Cor's picture drawn \(String(describing: corDrawn))")
        if let thumbDrawn, let corDrawn {
            // (The larger of its sides within a tenth of the picture's: an emoji has its own
            // shape, a thumb taller than it is wide.)
            XCTAssertEqual(thumbDrawn.minX, corDrawn.minX, accuracy: 4 * reactions.scale, "the thumb and the picture begin alike")
            let ratio = max(thumbDrawn.width, thumbDrawn.height) / max(corDrawn.width, corDrawn.height)
            XCTAssertTrue(ratio > 0.9 && ratio < 1.1, "the thumb drawn \(thumbDrawn), the picture \(corDrawn)")
        } else {
            XCTFail("the thumb drawn \(String(describing: thumbDrawn)), the picture \(String(describing: corDrawn))")
        }
        tabs().first { $0.label == "🎉 1" }!.tap()
        let adaParty = app.buttons.matching(NSPredicate(format: "identifier == 'reactor' AND label CONTAINS %@", ada.userId)).firstMatch
        XCTAssertTrue(adaParty.waitForExistence(timeout: 15), "who gave the party popper")
        XCTAssertEqual(app.buttons.matching(identifier: "reactor").count, 1, "one gave the party popper")
        tabs()[0].tap()
        XCTAssertTrue(given.element(boundBy: 2).waitForExistence(timeout: 15), "all of them again")
        XCTAssertTrue(tabs()[0].isSelected, "All, chosen again")
        // Drawn up, it stays up whichever chip is chosen.
        XCTAssertEqual(bar.frame.minY, drawnUp, accuracy: 1, "the sheet, still all the way up")
        element("reactions-close").tap()
        XCTAssertTrue(reacted.waitForNonExistence(timeout: 15), "the list, gone")
        // Who is touched in it is shown.
        press(thumbs, until: reacted, "who reacted, again")
        let bass = app.buttons.matching(NSPredicate(format: "identifier == 'reacted' AND label CONTAINS %@", "Bas Vermeer")).firstMatch
        XCTAssertTrue(bass.exists, "Bas among them")
        bass.tap()
        let who = element("person-id")
        XCTAssertTrue(who.waitForExistence(timeout: 30), "who Bas is")
        XCTAssertEqual(who.label, bas.userId)
        element("person-close").tap()
        XCTAssertTrue(who.waitForNonExistence(timeout: 15), "the conversation again")
        // A touch on the chip still gives one's own.
        tap(thumbs, until: app.buttons.matching(NSPredicate(format: "identifier == 'reaction' AND label == %@", "👍 3")).firstMatch,
            "one's own thumb given")

        // Who read it, seen a day later (the app is told so as it starts): yesterday, and at
        // what time. A touch on someone leads to who it is.
        app.terminate()
        app.launchArguments = ["--mute", "--a-day-later"]
        app.launch()
        if !readers.waitForExistence(timeout: 30) {
            touch(app.buttons["room \(kiln)"], until: readers, "the conversation, a day later")
        }
        tap(readers, until: reader, "the list of readers, a day later", timeout: 15)
        XCTAssertTrue(listed.element(boundBy: 2).waitForExistence(timeout: 15), "the three who read it, a day later")
        for row in listed.allElementsBoundByIndex {
            XCTAssertNotNil(row.label.range(of: #"Yesterday, \d{1,2}:\d{2}"#, options: .regularExpression), "\(row.label): yesterday")
        }
        reader.tap()
        XCTAssertTrue(who.waitForExistence(timeout: 30), "who Cor is")
        XCTAssertEqual(who.label, cor.userId)
        element("person-close").tap()
        XCTAssertTrue(who.waitForNonExistence(timeout: 15), "the conversation again, a day later")
    }

    func testWhoAsksToJoinAndTheOtherAccounts() async throws {
        let lab = try Lab()
        let run = Lab.run
        let pia = try await named(lab, "pia", "Pia Vermeer", picture: green)
        try await lab.register("pim\(run)", "pim-secret-1")
        let ada = try await named(lab, "ada", "Ada Vermeer", picture: blue)
        let bas = try await named(lab, "bas", "Bas Vermeer")
        let wheel = "Wheel room \(run)"
        let wheelId = try await pia.createKnockRoom(named: wheel)
        try await pia.send("the wheel is free", to: wheelId)

        signIn(lab, "pia\(run)", "pia-secret-1")
        touch(app.buttons["room \(wheel)"], until: message("the wheel is free"), "the conversation")
        try await ada.askIn(wheelId, saying: "for the course")
        try await bas.askIn(wheelId, saying: nil)
        XCTAssertTrue(element("join-requests").waitForExistence(timeout: 60), "who ask, over the conversation")
        try await eventually("both of them") { self.showing("2 people ask to join").exists }
        tap(app.buttons["join-requests-view"], until: app.navigationBars["Asking to join"], "who ask, and why")
        let why = element("join-request-reason")
        XCTAssertTrue(why.waitForExistence(timeout: 30), "why Ada asks")
        settle()
        shot("people-join-requests")
        // (By her name where the server tells it with her asking, as the lab Synapse does; by
        // her account's where it does not, as the lab asaroton.)
        let adas = app.descendants(matching: .any)
            .matching(NSPredicate(format: "identifier IN %@", ["asking Ada Vermeer", "asking ada\(run)"])).firstMatch
        let sheet = drawn(app.navigationBars["Asking to join"])
        row(adas, high: 72 * sheet.scale, "one who asks")
        // Why, under her name: in line with it, past her picture (where her row begins: in a
        // card, the row's own frame).
        note("why Ada asks: from \(why.frame.minX), her row from \(adas.frame.minX)")
        XCTAssertEqual(why.frame.minX - adas.frame.minX, 56 * sheet.scale, accuracy: 1, "why Ada asks, in line with her name")
        element("join-requests-close").tap()
        back()

        // A further account: the first is then among the others.
        openSettings("account")
        let add = element("add-account")
        reach(add, "the way to add an account")
        add.tap()
        let server = app.textFields["server"]
        XCTAssertTrue(server.waitForExistence(timeout: 30), "the sign-in form")
        server.tap()
        server.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: 80) + lab.url)
        app.textFields["username"].tap()
        app.textFields["username"].typeText("pim\(run)")
        app.secureTextFields["password"].tap()
        app.secureTextFields["password"].typeText("pim-secret-1")
        app.buttons["sign-in"].tap()
        XCTAssertTrue(server.waitForNonExistence(timeout: 60), "the sign-in form, gone")
        notNowToSavingThePassword()
        XCTAssertTrue(showing("No conversations yet.").waitForExistence(timeout: 60), "pim's empty list")
        openSettings("account")
        let other = element("account \(pia.userId)")
        reach(add, "the accounts, whole")
        reach(other, "pia among the accounts")
        XCTAssertTrue(showing("Pia Vermeer").exists && other.descendants(matching: .any)
            .matching(NSPredicate(format: "label CONTAINS %@", pia.userId)).firstMatch.exists, "by her name and address")
        XCTAssertTrue(element("switch-account \(pia.userId)").isHittable, "the way to her, a thing of its own")
        settle()
        shot("people-accounts")
        row(other, high: 72, "the other account")
    }

    /// A room's info and its people, in the theme's roles (design step 9c), pictured in light,
    /// dark and black as `step9c-<what>-<look>`, before and after: who ask to join over the
    /// conversation and in their sheet, who read a message and who reacted to it, the room's
    /// info (its picture to change, its name and topic), its people searched, someone's page
    /// with what marks them, and the page of someone banned. Quiet words in the theme's
    /// on-surface-variant (the room's topic), not iOS's paler grey.
    func testARoomsInfoAndItsPeopleInEachLook() async throws {
        // (Every look pictured, even where something before it was not as it should be.)
        continueAfterFailure = true
        let lab = try Lab()
        let run = Lab.run
        let pia = try await named(lab, "pia", "Pia Vermeer", picture: green)
        let ada = try await named(lab, "ada", "Ada Vermeer", picture: blue)
        let bas = try await named(lab, "bas", "Bas Vermeer")
        let cor = try await named(lab, "cor", "Cor Vermeer", picture: orange)
        let eve = try await named(lab, "eve", "Eve Vermeer")
        let fay = try await named(lab, "fay", "Fay Vermeer", picture: purple)
        let kiln = "Kiln club \(run)"
        let kilnId = try await pia.createRoom(named: kiln, invite: [ada.userId, bas.userId, cor.userId], topic: "Firing on Fridays")
        for one in [ada, bas, cor] { try await one.join(kilnId) }
        try await pia.setPower(of: bas.userId, to: 50, in: kilnId)
        try await pia.ban(eve.userId, saying: "never fired a pot", in: kilnId)
        let asked = "Lunch at one?"
        let lunch = try await ada.send(asked, to: kilnId)
        try await bas.react(to: lunch, with: "👍", in: kilnId)
        try await cor.react(to: lunch, with: "👍", in: kilnId)
        try await ada.react(to: lunch, with: "🎉", in: kilnId)
        try await bas.readUp(to: lunch, in: kilnId)
        try await cor.readUp(to: lunch, in: kilnId)
        // Fay asks to join, saying why, once anyone may ask.
        var rules = try await pia.state("m.room.join_rules", in: kilnId) ?? [:]
        rules["join_rule"] = "knock"
        try await pia.setState("m.room.join_rules", rules, in: kilnId)
        try await fay.askIn(kilnId, saying: "for the course")

        signIn(lab, "pia\(run)", "pia-secret-1")
        let row = app.buttons["room \(kiln)"]
        XCTAssertTrue(row.waitForExistence(timeout: 60), "the room, in the list")
        let thumbs = app.buttons.matching(NSPredicate(format: "identifier == 'reaction' AND label == %@", "👍 2")).firstMatch
        let readers = app.buttons.matching(NSPredicate(format: "identifier == 'readers' AND label CONTAINS %@", "Cor Vermeer")).firstMatch
        for look in ["light", "dark", "black"] {
            startAgain(in: look)
            touch(row, until: message(asked), "\(look): the conversation")
            XCTAssertTrue(thumbs.waitForExistence(timeout: 60), "\(look): the reactions")
            XCTAssertTrue(readers.waitForExistence(timeout: 60), "\(look): who read it")

            // Who ask to join: over the conversation, and in their sheet.
            XCTAssertTrue(element("join-requests").waitForExistence(timeout: 60), "\(look): who ask, over the conversation")
            settle()
            shot("step9c-join-requests-bar-\(look)")
            tap(app.buttons["join-requests-view"], until: app.navigationBars["Asking to join"], "\(look): who ask, and why")
            XCTAssertTrue(element("join-request-reason").waitForExistence(timeout: 30), "\(look): why Fay asks")
            settle()
            shot("step9c-join-requests-\(look)")
            element("join-requests-close").tap()
            XCTAssertTrue(app.navigationBars["Asking to join"].waitForNonExistence(timeout: 15), "\(look): their sheet, gone")

            // Who read it, and who reacted.
            let reader = app.buttons.matching(NSPredicate(format: "identifier == 'reader' AND label CONTAINS %@", "Cor Vermeer")).firstMatch
            tap(readers, until: reader, "\(look): who read it", timeout: 15)
            settle()
            shot("step9c-readers-\(look)")
            element("readers-close").tap()
            XCTAssertTrue(reader.waitForNonExistence(timeout: 15), "\(look): the readers, gone")
            let reacted = app.buttons.matching(NSPredicate(format: "identifier == 'reacted' AND label CONTAINS %@", "Cor Vermeer")).firstMatch
            press(thumbs, until: reacted, "\(look): who reacted")
            settle()
            shot("step9c-who-reacted-\(look)")
            element("reactions-close").tap()
            XCTAssertTrue(reacted.waitForNonExistence(timeout: 15), "\(look): who reacted, gone")

            // The room's info: its picture to change, its name and topic.
            touch(app.buttons["room-title"], until: element("people-row"), "\(look): the room's info")
            let topic = element("room-topic")
            XCTAssertTrue(topic.waitForExistence(timeout: 30), "\(look): the room's topic")
            settle()
            shot("step9c-room-info-\(look)")
            quietWords(in: topic.frame, look, "\(look): the room's topic")

            // Its people, searched.
            touch(element("people-row"), until: element("people-search"), "\(look): the room's people")
            XCTAssertTrue(element("member Bas Vermeer").waitForExistence(timeout: 30), "\(look): Bas among them")
            write("Vermeer", in: "people-search")
            XCTAssertTrue(element("member Ada Vermeer").waitForExistence(timeout: 30), "\(look): Ada, found")
            settle()
            shot("step9c-room-people-\(look)")

            // Bas's page, a moderator; and Eve's, banned.
            touch(element("member Bas Vermeer"), until: element("person-name"), "\(look): Bas's page")
            XCTAssertTrue(element("person-marks").waitForExistence(timeout: 30), "\(look): what marks him")
            settle()
            shot("step9c-person-\(look)")
            reach(element("report-person"), "\(look): the last action on his page")
            rowsTouch(from: element("person-remove"), to: element("report-person"), "\(look): what can be done about him")
            back()
            // (By her name where the server keeps it with her ban; by her account's where not.)
            tap(element("people-search-clear"), until: app.buttons["member Pia Vermeer"], "\(look): all of them again")
            let banned = app.descendants(matching: .any).matching(NSPredicate(format: "identifier BEGINSWITH 'banned '")).firstMatch
            for _ in 0..<4 where !(banned.exists && banned.isHittable) { app.swipeUp() }
            touch(banned, until: element("person-standing"), "\(look): Eve's page, banned")
            settle()
            shot("step9c-person-banned-\(look)")
            back()
            XCTAssertTrue(element("people-search").waitForExistence(timeout: 30), "\(look): the room's people again")
        }

        // The room's info once more, at the app's largest text, in light: the roles grow.
        app.terminate()
        app.launchArguments = ["--mute", "-brightness", "light", "-text-size", "largest"]
        app.launch()
        XCTAssertTrue(app.navigationBars.firstMatch.waitForExistence(timeout: 60), "the room list, at the largest text")
        if !app.buttons["room-title"].waitForExistence(timeout: 5) { touch(row, until: message(asked), "the conversation, at the largest text") }
        touch(app.buttons["room-title"], until: element("room-topic"), "the room's info, at the largest text")
        settle()
        shot("step9c-room-info-largest-light")
    }

    /// A touch can reach part of a row while the keyboard still covers its last line.
    /// Keep the pictures on both sides of a drag, including where iOS puts the keyboard.
    func testReachingTheLastAddressAndReportAfterSearching() async throws {
        let lab = try Lab()
        let run = Lab.run
        let pia = try await named(lab, "pia", "Pia Vermeer", picture: green)
        let ada = try await named(lab, "ada", "Ada Vermeer", picture: blue)
        let bas = try await named(lab, "bas", "Bas Vermeer")
        let cor = try await named(lab, "cor", "Cor Vermeer", picture: orange)
        let eve = try await named(lab, "eve", "Eve Vermeer")
        let kiln = "Kiln club \(run)"
        let room = try await pia.createRoom(named: kiln, invite: [ada.userId, bas.userId, cor.userId])
        for one in [ada, bas, cor] { try await one.join(room) }
        try await pia.setPower(of: bas.userId, to: 50, in: room)
        try await pia.ban(eve.userId, saying: "never fired a pot", in: room)
        signIn(lab, "pia\(run)", "pia-secret-1")
        let entry = app.buttons["room \(kiln)"]
        XCTAssertTrue(entry.waitForExistence(timeout: 60))

        let window = app.windows.firstMatch
        let keyboard = app.keyboards.firstMatch
        let marks = element("person-marks")
        func scroll(to row: XCUIElement, from anchor: XCUIElement, height: CGFloat, _ name: String, typing: Bool = false) {
            let screen = window.frame
            let top = app.navigationBars.firstMatch.frame.maxY
            // Include the glass above the keys, as in Audit. A drag can dismiss the keyboard.
            func bottom() -> CGFloat {
                keyboard.exists ? min(screen.maxY, keyboard.frame.minY - 24) : screen.maxY
            }
            func visible() -> Bool {
                guard row.exists else { return false }
                let frame = row.frame
                return !frame.isEmpty && frame.height >= height - 1 && screen.contains(frame)
                    && frame.minY >= top && frame.maxY <= bottom() && row.isHittable
            }
            func record(_ phase: String) {
                let frame = row.exists ? row.frame : .zero
                let keys = keyboard.exists ? keyboard.frame : .zero
                note("\(name) \(phase) screen \(screen) top \(top) row \(frame) keyboard \(keys)")
            }

            record("start")
            XCTAssertTrue(shot("\(name)-start"))
            XCTAssertEqual(keyboard.exists, typing, "\(name) keyboard before the drag")
            for attempt in 1...3 {
                // Start on Ada's row or the moderator's marks, away from Report and the keys.
                guard anchor.exists else { return XCTFail("\(name) lost its drag origin") }
                let y = anchor.frame.midY
                let distance = min(136, y - top - 16)
                guard y < bottom(), distance >= 44 else { return XCTFail("\(name) has no clear drag path") }
                let start = window.coordinate(withNormalizedOffset: .zero)
                    .withOffset(CGVector(dx: screen.width / 2, dy: y - screen.minY))
                start.press(forDuration: 0.05, thenDragTo: start.withOffset(CGVector(dx: 0, dy: -distance)),
                            withVelocity: .slow, thenHoldForDuration: 0.3)
                settle()
                record("drag \(attempt)")
                if visible() { break }
            }
            let keys = keyboard.exists ? keyboard.frame : .zero
            let frame = row.exists ? row.frame : .zero
            XCTAssertTrue(shot("\(name)-end"))
            XCTAssertTrue(visible(), "\(name) entirely in view")
            XCTAssertEqual(keyboard.exists ? keyboard.frame : .zero, keys, "\(name) keyboard through the picture")
            standsStill(row, at: frame, "\(name) stayed put through the picture")
        }

        for look in ["light", "dark", "black"] {
            startAgain(in: look)
            touch(entry, until: app.buttons["room-title"], "\(look) conversation")
            touch(app.buttons["room-title"], until: element("people-row"), "\(look) room info")
            touch(element("people-row"), until: element("people-search"), "\(look) people")
            let moderator = element("member Bas Vermeer")
            XCTAssertTrue(moderator.waitForExistence(timeout: 30))
            write("Vermeer", in: "people-search")
            XCTAssertEqual(element("people-search").value as? String, "Vermeer")
            XCTAssertTrue(showing("Members (2)").waitForExistence(timeout: 30))
            XCTAssertTrue(keyboard.waitForExistence(timeout: 10))
            settle()
            XCTAssertTrue(window.frame.intersects(keyboard.frame) && !keyboard.frame.isEmpty)
            let last = element("member Cor Vermeer")
            scroll(to: last, from: element("member Ada Vermeer"), height: 72, "people-last-\(look)", typing: true)
            XCTAssertTrue(last.label.contains(cor.userId), "the full address in the row's label")
            XCTAssertLessThanOrEqual(showing("Members (2)").frame.maxY, last.frame.minY + 0.1)

            touch(moderator, until: marks, "\(look) Bas's page")
            XCTAssertEqual(element("person-id").label, bas.userId)
            XCTAssertTrue(marks.label.contains("Moderator"))
            XCTAssertTrue(keyboard.waitForNonExistence(timeout: 10))
            XCTAssertTrue(element("person-ignore").waitForExistence(timeout: 30))
            settle()
            let report = element("report-person")
            scroll(to: report, from: marks, height: 56, "people-report-\(look)")
            XCTAssertTrue(report.label.contains("Report"))
            XCTAssertFalse(element("person-reported").exists)
            back()
            XCTAssertTrue(moderator.waitForExistence(timeout: 30))
        }
    }

    // MARK: - Measures

    /// The colours of the pictures people are given here, and as they show on screen.
    private let blue = Colour(red: 0, green: 71, blue: 171)
    private let orange = Colour(red: 191, green: 79, blue: 31)
    private let purple = Colour(red: 115, green: 51, blue: 153)
    private let green = Colour(red: 41, green: 120, blue: 69)

    /// Someone else, with a name and a picture of one colour where given, signed in through
    /// the API.
    private func named(_ lab: Lab, _ name: String, _ display: String?, picture: Colour? = nil) async throws -> Someone {
        let one = try await lab.register("\(name)\(Lab.run)", "\(name)-secret-1", signedIn: true)
        if let display { try await one.rename(to: display) }
        if let picture { try await one.setPicture(pngOf(picture.ui, width: 96, height: 96), mime: "image/png") }
        return one
    }

    /// Where something is drawn at the start of `row` (its picture, or a reaction where that
    /// stands), in points from the screen's top left: what differs well from the row's ground,
    /// in its first 64 points (as the sheet it is in is drawn: `scaled`). From one picture of
    /// the screen.
    private func drawnAtStart(of row: XCUIElement, scaled: CGFloat) -> CGRect? {
        guard let image = XCUIScreen.main.screenshot().image.cgImage else { return nil }
        let scale = CGFloat(image.width) / app.windows.firstMatch.frame.width
        let frame = row.frame
        let from = Int(frame.minX * scale)
        let to = min(from + Int(64 * scaled * scale), image.width)
        var bytes = [UInt8](repeating: 0, count: image.width * 4)
        var drawn: (x: ClosedRange<Int>, y: ClosedRange<Int>)?
        for line in max(0, Int(frame.minY * scale))..<min(image.height, Int(frame.maxY * scale)) {
            let read: Bool = bytes.withUnsafeMutableBytes { buffer in
                guard let context = CGContext(data: buffer.baseAddress, width: image.width, height: 1, bitsPerComponent: 8,
                                              bytesPerRow: image.width * 4, space: CGColorSpaceCreateDeviceRGB(),
                                              bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue) else { return false }
                context.draw(image, in: CGRect(x: 0, y: -(image.height - 1 - line), width: image.width, height: image.height))
                return true
            }
            guard read else { continue }
            func colour(_ x: Int) -> (Int, Int, Int) { (Int(bytes[x * 4]), Int(bytes[x * 4 + 1]), Int(bytes[x * 4 + 2])) }
            let ground = colour(min(from + Int(4 * scale), image.width - 1))
            for x in from..<to {
                let (r, g, b) = colour(x)
                if abs(r - ground.0) + abs(g - ground.1) + abs(b - ground.2) > 60 {
                    drawn = drawn.map { (min($0.x.lowerBound, x)...max($0.x.upperBound, x), min($0.y.lowerBound, line)...max($0.y.upperBound, line)) }
                        ?? (x...x, line...line)
                }
            }
        }
        return drawn.map {
            CGRect(x: CGFloat($0.x.lowerBound) / scale, y: CGFloat($0.y.lowerBound) / scale,
                   width: CGFloat($0.x.count) / scale, height: CGFloat($0.y.count) / scale)
        }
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

private func part(_ text: String) -> String {
    text.addingPercentEncoding(withAllowedCharacters: .alphanumerics.union(CharacterSet(charactersIn: "-._~")))!
}

private extension Someone {
    /// Gives this account a name to be shown by.
    func rename(to name: String) async throws {
        _ = try await lab.call("PUT", "/_matrix/client/v3/profile/\(part(userId))/displayname", ["displayname": name], token: token)
    }

    /// Gives `userId` that much power in the room (50: a moderator).
    func setPower(of userId: String, to level: Int, in roomId: String) async throws {
        var levels = try await state("m.room.power_levels", in: roomId) ?? [:]
        var users = levels["users"] as? [String: Any] ?? [:]
        users[userId] = level
        levels["users"] = users
        try await setState("m.room.power_levels", levels, in: roomId)
    }

    /// Says that this account has read the room up to an event.
    func readUp(to eventId: String, in roomId: String) async throws {
        _ = try await lab.call("POST", "/_matrix/client/v3/rooms/\(part(roomId))/receipt/m.read/\(part(eventId))", [:], token: token)
    }

    /// Makes a room that anyone may ask to join.
    func createKnockRoom(named name: String) async throws -> String {
        let answer = try await lab.call("POST", "/_matrix/client/v3/createRoom", [
            "name": name, "preset": "private_chat",
            "initial_state": [["type": "m.room.join_rules", "state_key": "", "content": ["join_rule": "knock"]]],
        ], token: token)
        return answer["room_id"] as! String
    }

    /// Asks to join a room, with why if given.
    func askIn(_ roomId: String, saying reason: String?) async throws {
        _ = try await lab.call("POST", "/_matrix/client/v3/knock/\(part(roomId))", reason.map { ["reason": $0] } ?? [:], token: token)
    }
}
