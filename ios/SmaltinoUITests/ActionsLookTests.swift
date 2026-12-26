import XCTest

/// The rows of what can be done, drawn as the lists of people and rooms are (ListRow,
/// SectionHeader), as Android's ActionsLookTest has them: the menu of a room in the list,
/// what the "+" starts, what can be done with a message, someone's menu beside a message,
/// the room's info and its pages of files and threads, and someone's page. Each is kept as a
/// picture (`actions-…`) and measured (ListLook.swift): a row of what can be done is one line
/// high (56 points), its drawing (24) where the drawings of the rows around it are, and its
/// words 16 after that; what cannot be undone, takes someone out, or reports (every Report)
/// is in the error colour, its words and its drawing, on a page as in a sheet. The menus are
/// iOS's own (a context menu, the "+"): there it is iOS's red of an item that cannot be
/// undone.
final class ActionsLookTests: RoomTest {
    /// Every screen pictured is looked over for accessibility as well (Audit.swift).
    override var audited: Bool { true }

    func testEveryRowOfWhatCanBeDone() async throws {
        let lab = try Lab()
        let run = Lab.run
        let pia = try await lab.register("pia\(run)", "pia-secret-1", signedIn: true)
        let ada = try await lab.register("ada\(run)", "ada-secret-1", signedIn: true)
        try await ada.callItself("Ada Vermeer")
        try await ada.setPicture(pngOf(blue.ui, width: 96, height: 96), mime: "image/png")
        let eve = try await lab.register("eve\(run)", "eve-secret-1")
        // Hers, with Ada in it, whom she may take out and ban, and Eve banned from it; and a
        // room to forward to.
        let kiln = try await pia.createRoom(named: "Kiln club", invite: [ada.userId])
        _ = try await pia.createRoom(named: "Notes", invite: [])
        try await ada.join(kiln)
        try await pia.ban(eve.userId, from: kiln)
        // A file in it, a thread, and what Ada said last.
        try await pia.sendFile(pngOf(glaze.ui, width: 96, height: 96), named: "glaze.png", mime: "image/png", as: "m.image", to: kiln)
        let root = try await ada.send("Glaze test on Friday", to: kiln)
        try await ada.answerInThread(of: root, "I will bring the cones", in: kiln)
        try await ada.send("The kiln is at 1200 degrees", to: kiln)

        signIn(lab, "pia\(run)", "pia-secret-1")
        let width = app.windows.firstMatch.frame.width
        let room = app.buttons["room Kiln club"]
        XCTAssertTrue(room.waitForExistence(timeout: 60), "the room in the list")
        waitFor(room, saying: "The kiln is at 1200 degrees", "what Ada said last, in the list")

        // The room's menu, from the list: reporting and leaving in iOS's red.
        let leave = app.buttons["room-leave"]
        hold(room, until: leave, "what can be done about the room")
        settle()
        shot("actions-room-menu")
        if checking {
            danger(inMenu: app.buttons["room-report"], "reporting, in the room's menu")
            danger(inMenu: leave, "leaving, in the room's menu")
            plain(app.buttons["room-favourite"], "a favourite, in the room's menu")
        }
        putAway(leave)

        // What the "+" starts: iOS's own menu.
        let person = app.buttons["start-person"]
        tap(app.buttons["start"], until: person, "what the + starts")
        settle()
        shot("actions-new")
        putAway(person)

        // What can be done with a message of Ada's: all there is, as the room's admin.
        tap(room, until: message("The kiln is at 1200 degrees"), "the conversation")
        let delete = element("action-delete")
        press(message("The kiln is at 1200 degrees"), until: delete, "what can be done with Ada's message")
        XCTAssertTrue(element("action-thread").waitForExistence(timeout: 15), "a reply in a thread among it")
        settle()
        shot("actions-message-actions")
        if checking {
            // (A sheet that is not all the way up is drawn a little smaller on iOS 26; its rows
            // reach across it.)
            let reply = element("action-reply")
            let edge = reply.frame.minX
            let scale = reply.frame.width / width
            let start = edge + 16 * scale
            for id in ["action-reply", "action-copy", "action-permalink", "action-select", "action-thread", "action-pin",
                       "action-forward", "action-report", "action-delete"] {
                actionRow(id, start: start, scale: scale)
            }
            danger("action-delete", "deleting a message", scale: scale)
            danger("action-report", "reporting a message", scale: scale)
            plain(reply, "replying")
            XCTAssertTrue(delete.isHittable && delete.frame.maxY <= app.windows.firstMatch.frame.maxY,
                          "all of it in sight, to the last: \(delete.frame)")
        }
        putAway(delete)

        // Ada's menu, by her picture beside what she said: iOS's own, taking her out, banning
        // her and reporting her in its red.
        let ban = app.buttons["Ban from room"]
        holdSender(of: "Glaze test on Friday", until: ban, "Ada's menu")
        settle()
        shot("actions-person-menu")
        if checking {
            danger(inMenu: app.buttons["Remove from room"], "taking her out, in her menu")
            danger(inMenu: ban, "banning her, in her menu")
            danger(inMenu: app.buttons["Report"], "reporting her, in her menu")
            plain(app.buttons["Slap"], "the trout, in her menu")
        }
        putAway(ban)

        // The room's info: what can be done with it, the ways to its pages, how much is heard
        // of it, and what cannot be undone.
        touch(app.buttons["room-title"], until: element("people-row"), "the room's info")
        let people = element("people-row")
        waitFor(people, saying: "People (2)", "the room's people, counted")
        settle()
        shot("actions-room-info")
        if checking {
            XCTAssertTrue(people.label.contains("1 banned"), "how many are banned, before the chevron: \(people.label)")
            // (In iOS's cards: their rows' content begins where the cards' own does.)
            // (Editing and the link are in the bar; inviting is a round button under the name.)
            let rows = ["people-row", "polls-row", "files-row", "threads-row", "room-settings"]
            for id in rows { actionRow(id) }
            // (The last of them, under the foot of the screen, drawn up first: what is measured
            // is across, which drawing it up does not change.)
            reach(element("room-roles"), "the way to the room's roles")
            settle()
            actionRow("room-roles")
            inLine(rows + ["room-roles"], "the info's rows")
        }
        // Measure the choices before going to the end, where their header can be off screen.
        let choices = ["hear-default", "hear-all", "hear-mentions", "hear-mute"]
        reach(element("hear-mute"), "all the notification choices")
        settle()
        shot("actions-room-notifications")
        if checking {
            for id in choices { actionRow(id) }
            chosen(element("hear-default"), "following the account, marked")
            // The header over the choices, its words where the choices' marks begin (a mark of
            // 24 about its middle).
            if let mark = measured["hear-default"] {
                header("Notifications", element("notifications-head"), at: mark.drawing - 12)
            }
        }
        let leaving = element("leave-room")
        reach(leaving, "the end of the room's info")
        settle()
        shot("actions-room-info-end")
        if checking {
            let rows = ["favourite-room", "mark-unread", "export-room", "report-room", "leave-room"]
            for id in rows { actionRow(id) }
            inLine(choices + rows, "the end of the info's rows")
            danger("report-room", "reporting the room")
            danger("leave-room", "leaving, on the page as in the menu")
            plain(element("export-room"), "exporting")
        }

        // Its files: each a row of two lines with its thumbnail, and the way to its message
        // under its words.
        let files = element("files-row")
        // (Above, by now: the info's end is a long way down.)
        for _ in 0..<4 where !(files.exists && files.isHittable) { app.swipeDown() }
        reach(files, "the way to the files")
        touch(files, until: element("room-file"), "the room's files")
        settle()
        shot("actions-files")
        if checking {
            let file = element("room-file")
            row(file, high: 72, "a file")
            picture(in: file, of: glaze, at: 16, "the file's thumbnail")
            words(in: file, past: 74, at: 88, "a file")
            let way = element("file-in-conversation")
            XCTAssertTrue(way.exists && way.frame.midX > file.frame.midX && abs(way.frame.midY - file.frame.midY) <= 2, "the way to its message at its end: \(way.frame) in \(file.frame)")
        }
        back()

        // Its threads: each by who began it, what they said and how many answered.
        let threads = element("threads-row")
        reach(threads, "the way to the threads")
        touch(threads, until: element("room-thread"), "the room's threads")
        settle()
        shot("actions-threads")
        if checking {
            let thread = element("room-thread")
            // Three lines: taller than two by a line of the typeface chosen (84 on Android).
            let high = thread.frame.height
            note("a thread: \(high) high")
            XCTAssertTrue(high > 73 && high < 90, "a thread, of three lines, is \(high) high")
            // (At the top of a row of three lines, as Material has it: measured across its middle.)
            let begins = firstPixel(at: thread.frame.minY + 8 + 20) { blue.near($0) }
            note("Ada's picture, who began it: from \(begins ?? -1)")
            XCTAssertEqual(begins ?? -1, 16, accuracy: 1.5, "Ada's picture, who began it, begins at \(begins ?? -1)")
            words(in: thread, past: 58, at: 72, "a thread")
        }
        back()

        // Ada's page, from the people: what can be done about her, as in her menu. (The info
        // was scrolled to its end before: its people are back up.)
        for _ in 0..<4 where !(people.exists && people.isHittable) { app.swipeDown() }
        reach(people, "the way to the people")
        touch(people, until: element("member Ada Vermeer"), "the room's people")
        touch(element("member Ada Vermeer"), until: element("person-ban"), "Ada's page")
        XCTAssertTrue(element("person-ignore").waitForExistence(timeout: 30), "the way to ignore her")
        settle()
        shot("actions-person")
        let reporting = element("report-person")
        reach(reporting, "the end of Ada's page")
        settle()
        shot("actions-person-end")
        if checking {
            let rows = ["person-slap", "person-remove", "person-ban", "person-ignore", "report-person"]
            for id in rows { actionRow(id) }
            inLine(rows, "the page's rows")
            danger("person-remove", "taking her out, on her page as in her menu")
            danger("person-ban", "banning her, on her page as in her menu")
            danger("report-person", "reporting her, on her page as in her menu")
            plain(element("person-slap"), "the trout, on her page")
            plain(element("person-ignore"), "ignoring her")
        }
    }

    /// At the largest size of text (AX5), the reactions one touch away over what can be done
    /// with a message, six emoji and the way to more, each in an equal share of the sheet's
    /// width: each wholly on the screen, its emoji drawn whole inside its share (not cut short
    /// to "…"), with room to spare on either side, as at the usual size. The emoji grow with
    /// the text only so far, as a drawing does (MessageActions.swift): at AX5 each filled its
    /// share of the row, some 47 points of 52 on an iPhone of 402, and touched the next (on a
    /// narrower one there is less). Pictured as `actions-reactions-largest`.
    func testAtTheLargestTextTheReactionsOneTouchAwayFitWhole() async throws {
        let lab = try Lab()
        let run = Lab.run
        let pia = try await lab.register("pia\(run)", "pia-secret-1", signedIn: true)
        let ada = try await lab.register("ada\(run)", "ada-secret-1", signedIn: true)
        let kiln = try await pia.createRoom(named: "Kiln club", invite: [ada.userId])
        try await ada.join(kiln)
        try await ada.send("The kiln is at 1200 degrees", to: kiln)

        app.launchArguments += ["-UIPreferredContentSizeCategoryName", "UICTContentSizeCategoryAccessibilityXXXL"]
        signIn(lab, "pia\(run)", "pia-secret-1")
        let room = app.buttons["room Kiln club"]
        XCTAssertTrue(room.waitForExistence(timeout: 60), "the room in the list")
        let said = message("The kiln is at 1200 degrees")
        tap(room, until: said, "the conversation")
        let more = element("react-more")
        press(said, until: more, "what can be done with Ada's message")
        settle()
        shot("actions-reactions-largest")

        // (Pia has picked none yet: the usual ones, in their order.)
        let screen = app.windows.firstMatch.frame
        let cells = ["👍", "❤️", "😂", "🎉", "😮", "😢"].map { ($0, element("react \($0)")) } + [("more", more)]
        var middles: [CGFloat] = []
        for (key, cell) in cells {
            guard there(cell, "the reaction \(key)") else { continue }
            let frame = cell.frame
            middles.append(frame.midY)
            // (Within half a point: frames are not always whole points.)
            XCTAssertTrue(screen.insetBy(dx: -0.5, dy: -0.5).contains(frame), "the reaction \(key) wholly on the screen: \(frame) in \(screen)")
            // What is drawn in it, across its middle: an emoji's colours (an emoji cut short is
            // "…" in the words' colour), and the way to more's dots in ink; inside it, 2 points
            // or more from both its edges, so that two never touch (at AX5 they did).
            let band = CGRect(x: frame.minX, y: frame.midY - 8, width: frame.width, height: 16)
            let drawn = key == "more" ? inkRuns(in: band).reduce(ClosedRange<CGFloat>?.none) { span($0, $1) } : coloured(in: band)
            note("the reaction \(key): \(frame), drawn \(drawn.map { "\($0)" } ?? "nothing")")
            guard let drawn else {
                XCTFail("the reaction \(key): nothing of it drawn in \(frame) (cut short?)")
                continue
            }
            XCTAssertTrue(drawn.lowerBound >= frame.minX + 2 && drawn.upperBound <= frame.maxX - 2,
                          "the reaction \(key) drawn inside its share, with room on either side: \(drawn) in \(frame.minX)...\(frame.maxX)")
            if key != "more" {
                // (A whole emoji, not a sliver of one.)
                XCTAssertGreaterThan(drawn.upperBound - drawn.lowerBound, 16, "the reaction \(key), whole: \(drawn)")
            }
        }
        XCTAssertTrue(middles.allSatisfy { abs($0 - (middles.first ?? 0)) < 1 }, "the reactions in one row: \(middles)")
        // (At AX5 the sheet stands all the way up, where a touch above it does not put it
        // away: drawn down by its top.)
        let window = app.windows.firstMatch
        for _ in 0..<3 where more.exists {
            window.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.11))
                .press(forDuration: 0.05, thenDragTo: window.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.95)),
                       withVelocity: .fast, thenHoldForDuration: 0)
            _ = more.waitForNonExistence(timeout: 5)
        }
        XCTAssertFalse(more.exists, "put away")
        // Back to the rooms: this test is about the sheet, and the conversation at AX5 is looked at
        // on its own (`testAtTheLargestTextALongNameInTheConversationShowsWhole`).
        back()
        XCTAssertTrue(app.buttons["start"].waitForExistence(timeout: 30), "the room list again")
    }

    /// At the largest size of text (AX5), a long name of one word in the conversation shows
    /// whole: in a line of who came ("You invited …") and over its owner's message. A name that
    /// fits on a line goes to one of its own, unbroken; one wider than a line breaks where it
    /// reaches the line's end, as the web's `overflow-wrap: anywhere` breaks a Matrix ID
    /// (docs/STYLE.md, "Large text"). The test ends on that conversation at AX5, which the
    /// audit of the screen a test ends on looks over (Audit.swift). That audit finds such a
    /// line of two lines cut off there ("You invited", "carlxip9afi"; "adamxip9afi" on Synapse),
    /// where it is whole: it passes over the line, and the line's lines are measured here
    /// instead. Pictured at the usual size and at AX5 (`who-came-usual`, `who-came-largest`).
    func testAtTheLargestTextALongNameInTheConversationShowsWhole() async throws {
        let lab = try Lab()
        let run = Lab.run
        let pia = try await lab.register("pia\(run)", "pia-secret-1", signedIn: true)
        // A name wider than a line at AX5, over a message; one that fits a line there by
        // itself, but not after "You invited" (a user's ID, as a name not chosen is); and a
        // short one.
        let bart = "bartholomewvermeer"
        let bartholomew = try await lab.register("bart\(run)", "bart-secret-1", signedIn: true)
        try await bartholomew.callItself(bart)
        let carl = try await lab.register("carl\(run)", "carl-secret-1", signedIn: true)
        try await carl.callItself("carlxip9afi")
        let ann = try await lab.register("ann\(run)", "ann-secret-1", signedIn: true)
        try await ann.callItself("Ann")
        // Bart in the room; Ann and Carl invited; Bart's word last, under them.
        let kiln = try await pia.createRoom(named: "Kiln club", invite: [bartholomew.userId])
        try await bartholomew.join(kiln)
        try await pia.invite(ann.userId, to: kiln)
        try await pia.invite(carl.userId, to: kiln)
        let said = "Hot"
        try await bartholomew.send(said, to: kiln)

        signIn(lab, "pia\(run)", "pia-secret-1")
        let room = app.buttons["room Kiln club"]
        XCTAssertTrue(room.waitForExistence(timeout: 60), "the room in the list")
        let short = lineOfWhoCame("You invited Ann")
        let long = lineOfWhoCame("You invited carlxip9afi")
        tap(room, until: message(said), "the conversation")
        reveal(long, "the line of who came")
        settle()
        shot("who-came-usual")
        note("usual: the lines \(short.frame) and \(long.frame), the name \(nameOver(bart).frame)")
        // (At the usual size, each on one line.)
        XCTAssertEqual(long.frame.height, short.frame.height, accuracy: 1, "\"You invited carlxip9afi\" on one line at the usual size")

        // At AX5: the app started again, at the conversation that was open.
        let largest = ["-UIPreferredContentSizeCategoryName", "UICTContentSizeCategoryAccessibilityXXXL"]
        app.terminate()
        app.launchArguments = app.launchArguments.filter { $0 != "--forget-everything" } + largest
        app.launch()
        XCTAssertTrue(message(said).waitForExistence(timeout: 60), "the conversation, at AX5")
        reveal(long, "the line of who came, at AX5")
        settle()
        // (The line opened stands at the top, with as much of what it stands for as fits: on
        // down to the last of it.)
        let down = app.buttons["jump-latest"]
        if down.exists { down.tap() }
        settle()
        shot("who-came-largest")
        let window = app.windows.firstMatch.frame
        let name = nameOver(bart)
        note("largest: the lines \(short.frame) and \(long.frame), the name \(name.frame), the message \(message(said).frame), in \(window)")
        for (what, element) in [("\"You invited Ann\"", short), ("\"You invited carlxip9afi\"", long), ("the name over Bart's message", name)] {
            guard there(element, what) else { continue }
            XCTAssertTrue(window.insetBy(dx: -0.5, dy: -0.5).contains(element.frame), "\(what) wholly on the screen: \(element.frame) in \(window)")
        }
        // "You invited", and the name on a line of its own: two lines, as high as two of the
        // one line of "You invited Ann" (cut short, it would be one). The long name over
        // Bart's message, broken where it reaches the line's end, higher than two of those:
        // more than one line of its larger words.
        let line = short.frame.height
        XCTAssertEqual(long.frame.height, 2 * line, accuracy: 2, "\"You invited carlxip9afi\" on two lines at AX5: \(long.frame.height) for one of \(line)")
        XCTAssertGreaterThan(name.frame.height, 2 * line, "the name over Bart's message on more than one line at AX5: \(name.frame)")
        // (The test ends here, on the conversation at AX5, for the audit.)
    }

    /// A line of who came and went, by its words.
    private func lineOfWhoCame(_ words: String) -> XCUIElement {
        app.descendants(matching: .any).matching(NSPredicate(format: "label == %@", words)).firstMatch
    }

    /// The name over a message, by its words.
    private func nameOver(_ name: String) -> XCUIElement {
        app.staticTexts.matching(NSPredicate(format: "label == %@", name)).firstMatch
    }

    /// Whether the looks are checked as well as shown (false only to take pictures of the
    /// look before it).
    /// What can be done with a message and a room's own pages, in the theme's roles (design
    /// step 9c), pictured in light, dark and black as `step9c-<what>-<look>`, before and
    /// after: the bar of what is pinned and its page, what can be done with a message, its
    /// earlier versions, a message chosen to forward and where to, and the room's files, its
    /// settings and the form of its export. The words under the bar of what is pinned and its marks in
    /// the theme's roles: its drawing in the primary, its chevron in the quiet role.
    func testWhatCanBeDoneWithAMessageAndARoomsPagesInEachLook() async throws {
        // (Every look pictured, even where something before it was not as it should be.)
        continueAfterFailure = true
        let lab = try Lab()
        let run = Lab.run
        let pia = try await lab.register("pia\(run)", "pia-secret-1", signedIn: true)
        let ada = try await lab.register("ada\(run)", "ada-secret-1", signedIn: true)
        try await ada.callItself("Ada Vermeer")
        try await ada.setPicture(pngOf(blue.ui, width: 96, height: 96), mime: "image/png")
        // Hers, with Ada in it: a file, a message corrected twice and pinned, and what Ada
        // said last; and a room to forward to.
        let kiln = try await pia.createRoom(named: "Kiln club", invite: [ada.userId])
        _ = try await pia.createRoom(named: "Notes", invite: [])
        try await ada.join(kiln)
        try await pia.sendFile(pngOf(glaze.ui, width: 96, height: 96), named: "glaze.png", mime: "image/png", as: "m.image", to: kiln)
        let hot = try await ada.send("the kiln is at 800 degrees", to: kiln)
        try await ada.correct(hot, to: "the kiln is at 780 degrees", in: kiln)
        try await ada.correct(hot, to: "the kiln is at 760 degrees", in: kiln)
        try await pia.setState("m.room.pinned_events", ["pinned": [hot]], in: kiln)
        try await ada.send("and the lid is shut", to: kiln)

        signIn(lab, "pia\(run)", "pia-secret-1")
        let room = app.buttons["room Kiln club"]
        XCTAssertTrue(room.waitForExistence(timeout: 60), "the room in the list")
        let last = message("and the lid is shut")
        let corrected = message("the kiln is at 760 degrees")
        for look in ["light", "dark", "black"] {
            startAgain(in: look)
            touch(room, until: last, "\(look): the conversation")

            // The bar of what is pinned, over the conversation, and its page.
            let bar = app.buttons["pinned-open"]
            XCTAssertTrue(bar.waitForExistence(timeout: 60), "\(look): the bar of what is pinned")
            settle()
            shot("step9c-pinned-bar-\(look)")
            // (Its chevron alone: the 24 points that end 12 before its end, in the 14 about its
            // middle, where the chevron stands at any height of the bar.)
            quietWords(in: CGRect(x: bar.frame.maxX - 36, y: bar.frame.midY - 7, width: 24, height: 14),
                       look, "\(look): the chevron of the bar of what is pinned")
            tap(bar, until: app.buttons["pinned-message"], "\(look): what is pinned")
            settle()
            shot("step9c-pinned-\(look)")
            checkUnpinContrast(look)
            element("pinned-close").tap()
            XCTAssertTrue(app.buttons["pinned-message"].waitForNonExistence(timeout: 15), "\(look): what is pinned, closed")

            // What can be done with Ada's last message.
            press(last, until: element("action-reply"), "\(look): what can be done with Ada's message")
            settle()
            shot("step9c-message-actions-\(look)")
            touch(element("action-delete"), until: app.alerts.textFields.firstMatch, "the optional reason for deleting")
            settle()
            shot("deleting-message-\(look)")
            app.alerts.buttons["Cancel"].tap()
            XCTAssertTrue(app.alerts.firstMatch.waitForNonExistence(timeout: 10))
            let ignore = app.switches["report-ignore"]
            tap(element("action-report"), until: ignore, "\(look): reporting it, and ignoring her")
            settle()
            shot("report-and-ignore-\(look)")
            element("cancel").tap()
            XCTAssertTrue(ignore.waitForNonExistence(timeout: 10))
            putAway(element("action-reply"))

            // The corrected one's earlier versions.
            press(corrected, until: element("action-versions"), "\(look): its versions offered")
            tap(element("action-versions"), until: element("version"), "\(look): its earlier versions")
            settle()
            shot("step9c-versions-\(look)")
            element("versions-close").tap()
            XCTAssertTrue(element("version").waitForNonExistence(timeout: 15), "\(look): the versions, gone")

            // Ada's last message chosen to forward, and where to.
            press(last, until: element("action-select"), "\(look): choosing offered")
            tap(element("action-select"), until: element("choosing-bar"), "\(look): the bar of what is chosen")
            settle()
            shot("step9c-forward-\(look)")
            tap(element("forward-chosen"), until: element("forward-to Notes"), "\(look): where to forward it")
            settle()
            shot("step9c-forward-to-\(look)")
            forwardOutOfReachThenReady(look, listening: look == "light")
            element("forward-cancel").tap()
            XCTAssertTrue(element("forward-to Notes").waitForNonExistence(timeout: 15), "\(look): the choice, gone")
            element("choosing-cancel").tap()
            XCTAssertTrue(element("composer").waitForExistence(timeout: 15), "\(look): the box again")

            // The room's files, its settings and its export.
            touch(app.buttons["room-title"], until: element("files-row"), "\(look): the room's info")
            touch(element("files-row"), until: element("room-file"), "\(look): the room's files")
            settle()
            shot("step9c-room-files-\(look)")
            back()
            let settings = element("room-settings")
            reach(settings, "\(look): the way to the room's settings")
            touch(settings, until: element("joining-invited"), "\(look): the room's settings")
            settle()
            shot("step9c-room-settings-\(look)")
            reach(element("room-version"), "\(look): the room's version")
            settle()
            shot("step9c-room-settings-end-\(look)")
            back()
            let export = element("export-room")
            reach(export, "\(look): the way to export the room")
            // (Its form: the export, once begun, is done before a first look in a room this
            // small, and the system then asks where to save it: RoomInfoTests.)
            touch(export, until: element("export-go"), "\(look): the export's form")
            settle()
            shot("step9c-export-\(look)")
            element("cancel").tap()
            XCTAssertTrue(element("export-go").waitForNonExistence(timeout: 15), "\(look): the export's form, gone")
        }
    }

    /// Where to forward to, nothing chosen yet: "Forward" at the foot readable and out of
    /// reach (`answerOutOfReach`), heard by VoiceOver as dimmed where `listening` (and where
    /// it can be run here), and a touch on it does nothing. Then Notes chosen: "Forward to 1
    /// conversation", ready, its words on-primary 4.5:1 or more, as large as it was out of
    /// reach (`step9c-forward-selected-<look>`); and Notes let go again, out of reach again.
    private func forwardOutOfReachThenReady(_ look: String, listening: Bool) {
        let notes = element("forward-to Notes")
        let answer = app.buttons["send-to"]
        let before = answerOutOfReach("Forward", look)
        if listening, let heard = voiceOverSays("\(look): Forward, out of reach", until: { $0.contains("Forward") && !$0.contains("Forward to") }) {
            XCTAssertTrue(heard.last?.contains("dimmed") == true, "\(look): Forward heard as out of reach: \(heard)")
        }
        answer.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5)).tap()
        settle()
        XCTAssertTrue(notes.exists && !answer.isEnabled, "\(look): a touch on Forward, out of reach, did nothing")
        notes.tap()
        let ready = app.buttons.matching(NSPredicate(format: "identifier == 'send-to' AND label == 'Forward to 1 conversation'")).firstMatch
        XCTAssertTrue(ready.waitForExistence(timeout: 10), "\(look): ready to forward to Notes")
        XCTAssertTrue(ready.isEnabled, "\(look): in reach, Notes chosen")
        settle()
        shot("step9c-forward-selected-\(look)")
        checkPrimaryLabel("send-to")
        note("\(look): Forward \(before) out of reach, \(ready.frame) ready")
        XCTAssertEqual(ready.frame.height, before.height, accuracy: 1, "\(look): as high, ready as out of reach")
        notes.tap()
        let outAgain = app.buttons.matching(NSPredicate(format: "identifier == 'send-to' AND label == 'Forward'")).firstMatch
        XCTAssertTrue(outAgain.waitForExistence(timeout: 10), "\(look): Notes let go again")
        XCTAssertFalse(outAgain.isEnabled, "\(look): out of reach again")
    }

    /// One pinned message here, on a plain row. Compare the two most frequent
    /// exact sRGB colours before any rounding, ignoring isolated edge pixels. (Those
    /// within two steps of the ground are the ground: half the screen high, the sheet is
    /// glass, and what is behind it makes one grey of it here and the next one there.)
    private func checkUnpinContrast(_ look: String) {
        guard auditing else { return }
        let matches = app.buttons.matching(identifier: "pinned-unpin")
        let unpin = matches.firstMatch
        guard matches.count == 1, unpin.isEnabled, unpin.isHittable else {
            XCTFail("\(look) expected one enabled Unpin button")
            return
        }
        let frame = unpin.frame
        let screenWidth = app.windows.firstMatch.frame.width
        guard screenWidth > 0, let image = XCUIScreen.main.screenshot().image.cgImage else {
            XCTFail("\(look) missing Unpin picture")
            return
        }
        let scale = CGFloat(image.width) / screenWidth
        let box = frame.applying(CGAffineTransform(scaleX: scale, y: scale)).integral
        guard !box.isEmpty, CGRect(x: 0, y: 0, width: image.width, height: image.height).contains(box),
              let crop = image.cropping(to: box), let space = CGColorSpace(name: CGColorSpace.sRGB) else {
            XCTFail("\(look) cannot sample Unpin in \(frame)")
            return
        }
        let (w, h) = (crop.width, crop.height)
        var bytes = [UInt8](repeating: 0, count: w * h * 4)
        let drawn = bytes.withUnsafeMutableBytes { buffer -> Bool in
            let format = CGImageAlphaInfo.noneSkipLast.rawValue | CGBitmapInfo.byteOrder32Big.rawValue
            guard let context = CGContext(data: buffer.baseAddress, width: w, height: h, bitsPerComponent: 8,
                                          bytesPerRow: w * 4, space: space, bitmapInfo: format) else { return false }
            context.draw(crop, in: CGRect(x: 0, y: 0, width: w, height: h))
            return true
        }
        var counts: [Int: Int] = [:]
        for i in stride(from: 0, to: bytes.count, by: 4) {
            let rgb = Int(bytes[i]) << 16 | Int(bytes[i + 1]) << 8 | Int(bytes[i + 2])
            counts[rgb, default: 0] += 1
        }
        let sorted = counts.sorted { $0.value > $1.value }
        let isGround = { (rgb: Int) in
            [16, 8, 0].allSatisfy { abs((rgb >> $0) & 0xff - (sorted[0].key >> $0) & 0xff) <= 2 }
        }
        let ground = sorted.filter { isGround($0.key) }.map(\.value).reduce(0, +)
        let ranked = Array(sorted.prefix(1)) + sorted.filter { !isGround($0.key) }
        guard drawn, ranked.count >= 2, ground * 2 > w * h, ranked[1].value >= 32,
              ranked.count == 2 || ranked[1].value > ranked[2].value else {
            XCTFail("\(look) ambiguous ground or ink for Unpin in \(frame)")
            return
        }
        func luminance(_ colour: Int) -> Double {
            func channel(_ v: Int) -> Double {
                let x = Double(v & 255) / 255
                return x <= 0.04045 ? x / 12.92 : pow((x + 0.055) / 1.055, 2.4)
            }
            return 0.2126 * channel(colour >> 16) + 0.7152 * channel(colour >> 8) + 0.0722 * channel(colour)
        }
        let (a, b) = (luminance(ranked[0].key), luminance(ranked[1].key))
        let ratio = (max(a, b) + 0.05) / (min(a, b) + 0.05)
        let colours = ranked.prefix(2).map { String(format: "#%06X", $0.key) }
        note("\(look) Unpin in \(frame) ground and ink \(colours) contrast \(ratio)")
        XCTAssertGreaterThanOrEqual(ratio, 4.5, "\(look) Unpin in \(frame) ground and ink \(colours)")
    }

    private let checking = true

    // MARK: - Measures

    /// Ada's picture and the file's: squares of one colour.
    private let blue = Colour(red: 0, green: 71, blue: 171)
    private let glaze = Colour(red: 190, green: 80, blue: 30)
    /// The error colour, as the light theme has it (Theme.swift).
    private let error = Colour(red: 0xBA, green: 0x1A, blue: 0x1A)

    /// Red, as words and drawings in the error colour are, or in iOS's red of a menu's item
    /// that cannot be undone: much more red than anything else.
    private func red(_ colour: Colour) -> Bool { colour.red - max(colour.green, colour.blue) > 90 }

    /// From the first of two runs to the end of the other.
    private func span(_ one: ClosedRange<CGFloat>?, _ other: ClosedRange<CGFloat>) -> ClosedRange<CGFloat> {
        guard let one else { return other }
        return min(one.lowerBound, other.lowerBound)...max(one.upperBound, other.upperBound)
    }

    /// Where something of many colours (an emoji: far from any grey, as the words and the
    /// sheet are) stands across `rect` (in points from the screen's top left): from the first
    /// such point to the last, in points from the screen's edge. From one picture of the screen.
    private func coloured(in rect: CGRect) -> ClosedRange<CGFloat>? {
        guard let image = XCUIScreen.main.screenshot().image.cgImage else { return nil }
        let scale = CGFloat(image.width) / app.windows.firstMatch.frame.width
        let area = CGRect(x: rect.minX * scale, y: rect.minY * scale, width: rect.width * scale, height: rect.height * scale)
            .integral.intersection(CGRect(x: 0, y: 0, width: image.width, height: image.height))
        guard !area.isEmpty, let part = image.cropping(to: area) else { return nil }
        let (width, height) = (part.width, part.height)
        var bytes = [UInt8](repeating: 0, count: width * height * 4)
        let drawn: Bool = bytes.withUnsafeMutableBytes { buffer in
            guard let context = CGContext(data: buffer.baseAddress, width: width, height: height, bitsPerComponent: 8,
                                          bytesPerRow: width * 4, space: CGColorSpaceCreateDeviceRGB(),
                                          bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue) else { return false }
            context.draw(part, in: CGRect(x: 0, y: 0, width: width, height: height))
            return true
        }
        guard drawn else { return nil }
        var first: Int?
        var last: Int?
        for y in 0..<height {
            for x in 0..<width {
                let at = (y * width + x) * 4
                let (r, g, b) = (Int(bytes[at]), Int(bytes[at + 1]), Int(bytes[at + 2]))
                guard max(r, g, b) - min(r, g, b) > 80 else { continue }
                first = min(first ?? x, x)
                last = max(last ?? x, x)
            }
        }
        guard let first, let last else { return nil }
        return (area.minX + CGFloat(first)) / scale...(area.minX + CGFloat(last + 1)) / scale
    }

    /// Where the rows of what can be done have the middle of their drawing and the start of
    /// their words, by the names the tests know them by, as `actionRow` measured them.
    private var measured: [String: (drawing: CGFloat, words: CGFloat)] = [:]

    /// The drawing and the words of the row known as `id`: the first two runs of ink along its
    /// middle (not as far as its end, where a chevron and what is known before it stand).
    private func drawingAndWords(_ id: String, scale: CGFloat = 1) -> (drawing: ClosedRange<CGFloat>, words: ClosedRange<CGFloat>)? {
        let frame = element(id).frame
        let runs = inkRuns(in: CGRect(x: frame.minX + 2, y: frame.midY - 10 * scale, width: frame.width * 0.7, height: 20 * scale))
        guard runs.count >= 2 else { return nil }
        return (runs[0], runs[1])
    }

    /// That the row known as `id` is a row of what can be done: one line high (56 points,
    /// smaller as a sheet is drawn smaller: `scale`), its drawing (24) about its middle 12 after
    /// where its content begins (`start`, where it is known: in a card, the card's own inset),
    /// and its words 16 after the drawing.
    private func actionRow(_ id: String, start: CGFloat? = nil, scale: CGFloat = 1, file: StaticString = #filePath, line: UInt = #line) {
        let row = element(id)
        guard there(row, id, file: file, line: line) else { return }
        self.row(row, high: 56 * scale, id, file: file, line: line)
        guard let found = drawingAndWords(id, scale: scale) else {
            XCTFail("\(id): no drawing and words in it", file: file, line: line)
            return
        }
        let (drawing, words) = found
        let middle = (drawing.lowerBound + drawing.upperBound) / 2
        note("\(id): its drawing from \(drawing.lowerBound) to \(drawing.upperBound), its words from \(words.lowerBound); the row from \(row.frame.minX)")
        if let start {
            XCTAssertEqual(middle, start + 12 * scale, accuracy: 2, "\(id): its drawing about \(middle), not \(start + 12 * scale)",
                           file: file, line: line)
        }
        XCTAssertLessThan(drawing.upperBound - drawing.lowerBound, 30 * scale, "\(id): a drawing of \(drawing)", file: file, line: line)
        // (A letter's own room before it: a point or so.)
        XCTAssertEqual(words.lowerBound - middle, 28 * scale, accuracy: 2.5,
                       "\(id): its words from \(words.lowerBound), its drawing about \(middle)", file: file, line: line)
        measured[id] = (middle, words.lowerBound)
    }

    /// That the rows of `ids`, measured, have their drawings and their words in line.
    private func inLine(_ ids: [String], _ what: String, file: StaticString = #filePath, line: UInt = #line) {
        let found = ids.compactMap { measured[$0] }
        guard found.count == ids.count, let first = found.first else {
            XCTFail("\(what): not all measured", file: file, line: line)
            return
        }
        note("\(what): drawings about \(found.map(\.drawing)), words from \(found.map(\.words))")
        // (iOS's drawings are not all as wide on either side of their middle: one with a badge
        // has more ink on the badge's side, 2 points off.)
        XCTAssertTrue(found.allSatisfy { abs($0.drawing - first.drawing) < 3 }, "\(what): drawings about \(found.map(\.drawing))",
                      file: file, line: line)
        XCTAssertTrue(found.allSatisfy { abs($0.words - first.words) < 1.5 }, "\(what): words from \(found.map(\.words))",
                      file: file, line: line)
    }

    /// That the drawing and the words of the row known as `id` are in the error colour.
    private func danger(_ id: String, _ what: String, scale: CGFloat = 1, file: StaticString = #filePath, line: UInt = #line) {
        guard there(element(id), what, file: file, line: line), let found = drawingAndWords(id, scale: scale) else {
            XCTFail("\(what): no drawing and words in it", file: file, line: line)
            return
        }
        let band = (element(id).frame.midY - 10 * scale)...(element(id).frame.midY + 10 * scale)
        func inError(_ run: ClosedRange<CGFloat>) -> Bool {
            anyPixel(in: CGRect(x: run.lowerBound, y: band.lowerBound, width: run.upperBound - run.lowerBound,
                                height: band.upperBound - band.lowerBound)) { error.near($0) }
        }
        XCTAssertTrue(inError(found.drawing), "\(what): its drawing in the error colour", file: file, line: line)
        XCTAssertTrue(inError(found.words), "\(what): its words in the error colour", file: file, line: line)
    }

    /// That an item of one of iOS's menus is in its red: its drawing (at its start, on iOS 26
    /// and later) and its words (after it).
    private func danger(inMenu item: XCUIElement, _ what: String, file: StaticString = #filePath, line: UInt = #line) {
        guard there(item, what, file: file, line: line) else { return }
        let frame = item.frame.insetBy(dx: 2, dy: 4)
        let drawing = CGRect(x: frame.minX, y: frame.minY, width: 56, height: frame.height)
        let words = CGRect(x: frame.minX + 60, y: frame.minY, width: frame.width - 60, height: frame.height)
        XCTAssertTrue(anyPixel(in: words, red), "\(what): its words in red", file: file, line: line)
        XCTAssertTrue(anyPixel(in: drawing, red), "\(what): its drawing in red", file: file, line: line)
    }

    /// That nothing in `row` is red.
    private func plain(_ row: XCUIElement, _ what: String, file: StaticString = #filePath, line: UInt = #line) {
        guard there(row, what, file: file, line: line) else { return }
        XCTAssertFalse(anyPixel(in: row.frame.insetBy(dx: 2, dy: 2), red), "\(what): red", file: file, line: line)
    }

    // MARK: - Ways

    /// Waits until what `element` says holds `text`.
    private func waitFor(_ element: XCUIElement, saying text: String, _ what: String, seconds: Double = 60) {
        let until = Date().addingTimeInterval(seconds)
        while Date() < until {
            if element.exists && element.label.contains(text) { return }
            notNowToSavingThePassword(seconds: 0)
            Thread.sleep(forTimeInterval: 0.5)
        }
        XCTFail("not within \(Int(seconds)) s: \(what); it says \"\(element.exists ? element.label : "nothing")\"")
    }

    /// Presses a room's row long until `then` shows; back to the list where a press ended as
    /// a touch and opened the room.
    private func hold(_ room: XCUIElement, until then: XCUIElement, _ what: String) {
        for _ in 0..<4 where !then.exists {
            if !room.exists && element("composer").exists { app.navigationBars.buttons.firstMatch.tap() }
            XCTAssertTrue(room.waitForExistence(timeout: 30), "the room in the list")
            still(room)
            notNowToSavingThePassword(seconds: 0)
            room.press(forDuration: 1)
            _ = then.waitForExistence(timeout: 8)
        }
        XCTAssertTrue(then.exists, what)
    }

    /// Puts a menu or a sheet away with a touch above it, until `shown` (something in it) is gone.
    private func putAway(_ shown: XCUIElement) {
        for _ in 0..<3 where shown.exists {
            app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.08)).tap()
            _ = shown.waitForNonExistence(timeout: 5)
        }
        XCTAssertFalse(shown.exists, "put away")
    }
}

private func part(_ text: String) -> String {
    text.addingPercentEncoding(withAllowedCharacters: .alphanumerics.union(CharacterSet(charactersIn: "-._~")))!
}

private extension Someone {
    /// Gives this account a name to be shown by.
    func callItself(_ name: String) async throws {
        _ = try await lab.call("PUT", "/_matrix/client/v3/profile/\(part(userId))/displayname", ["displayname": name], token: token)
    }

    /// Says something in the thread under the message `root`, as a client that knows threads does.
    func answerInThread(of root: String, _ text: String, in roomId: String) async throws {
        _ = try await lab.call("PUT", "/_matrix/client/v3/rooms/\(part(roomId))/send/m.room.message/\(UUID().uuidString)", [
            "msgtype": "m.text", "body": text,
            "m.relates_to": ["rel_type": "m.thread", "event_id": root, "is_falling_back": true, "m.in_reply_to": ["event_id": root]],
        ], token: token)
    }
}
