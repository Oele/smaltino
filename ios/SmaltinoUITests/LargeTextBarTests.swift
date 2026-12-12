import XCTest

/// At an accessibility size of text (the owner's choice, 2026-12-11, the same on Android and the
/// web: docs/STYLE.md, "Large text"): a setting's switch stands under its words, where they
/// begin, the words the whole width (ListRow.swift); and the bar over a conversation is one
/// row: the way back, the room's picture, its name on one line, and "More", which holds the
/// call, the reading view, the search and the room's info, each of which works from there
/// (RoomBarButtons.swift). A long name is cut short in the bar on purpose, and stays whole
/// where it can be had: in the title's label, which VoiceOver reads, and in the room's info
/// (what the accessibility audit counts on to pass the cut over: Audit.swift, `barTitle`).
/// Pictures: `large-switches`, `large-bar`, `large-bar-more`.
/// As Android's RoomBarTest and ListRowTest, and the web's chat.spec.ts.
final class LargeTextBarTests: RoomTest {
    /// smaltino's accent by day, the colour of a switch that is on.
    private let primary = Colour(red: 0x7E, green: 0x57, blue: 0x0F)

    func testAtAnAccessibilitySizeASwitchStandsUnderItsWordsAndTheBarIsOneRow() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "ivy\(run)"
        let mine = try await lab.register(me, "ivy-secret-1", signedIn: true)
        let bo = try await lab.register("bo\(run)", "bo-secret-1", signedIn: true)
        let room = "Mosaic workshop of the northern studio \(run)"
        let roomId = try await bo.createRoom(named: room, invite: [mine.userId])
        try await mine.join(roomId)
        try await bo.send("the tesserae are cut", to: roomId)

        app.launchArguments += ["-UIPreferredContentSizeCategoryName", "UICTContentSizeCategoryAccessibilityL"]
        signIn(lab, me, "ivy-secret-1")

        // The settings: what is told to others, its two switches on, each under its words.
        openSettings()
        let window = app.windows.firstMatch.frame
        for id in ["read-receipts", "online-status"] {
            let row = app.switches[id]
            reach(row, "the switch \(id)")
            if !isOn(row) { flip(id) }
            // (All of the row in sight, its foot too, where the switch is.)
            for _ in 0..<8 where row.frame.maxY > window.maxY - 40 {
                app.windows.firstMatch.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.6))
                    .press(forDuration: 0.05, thenDragTo: app.windows.firstMatch.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.45)))
            }
            settle()
            if id == "read-receipts" { shot("large-switches") }
            let frame = row.frame
            guard let track = box(of: primary, in: frame) else {
                XCTFail("\(id): its switch, drawn in the accent, in its row \(frame)")
                return
            }
            // The words: the ink over the switch.
            let words = inkRuns(in: CGRect(x: frame.minX, y: frame.minY + 4, width: frame.width, height: max(1, track.minY - frame.minY - 8)), gap: 12)
            note("large: \(id), its row \(frame), its switch \(track), its words' ink \(words)")
            XCTAssertGreaterThan(track.minY, frame.midY, "\(id): the switch under its words, in the row's lower part: \(track), \(frame)")
            XCTAssertFalse(words.isEmpty, "\(id): its words over the switch")
            if let first = words.first, let last = words.last {
                XCTAssertLessThan(abs(track.minX - first.lowerBound), 4, "\(id): the switch where its words begin: \(track), \(words)")
                XCTAssertGreaterThan(last.upperBound, track.maxX + 40, "\(id): the words the whole width, past where the switch ends: \(words), \(track)")
            }
            XCTAssertLessThan(track.minX, frame.midX, "\(id): the switch at the row's start, not its end: \(track), \(frame)")
        }
        closeAccount()

        // The conversation: the bar one row, its buttons in "More".
        let title = app.buttons["room-title"]
        let more = app.buttons["room-more"]
        tap(app.buttons["room \(room)"], until: more, "the conversation, with \"More\" in its bar")
        XCTAssertTrue(message("the tesserae are cut").waitForExistence(timeout: 30), "what Bo said")
        settle()
        shot("large-bar")
        let bar = app.navigationBars.firstMatch.frame
        let back = app.navigationBars.buttons.element(boundBy: 0).frame
        note("large: the bar \(bar), back \(back), the title \(title.frame), More \(more.frame)")
        XCTAssertFalse(element("title-band").exists, "no band under the bar")
        for (what, frame) in [("the way back", back), ("the room's name", title.frame), ("More", more.frame)] {
            XCTAssertTrue(frame.minY >= bar.minY - 1 && frame.maxY <= bar.maxY + 1, "\(what) in the bar's one row: \(frame), \(bar)")
            XCTAssertLessThan(abs(frame.midY - back.midY), 4, "\(what) level with the way back: \(frame), \(back)")
        }
        XCTAssertTrue(back.maxX <= title.frame.minX + 1 && title.frame.maxX <= more.frame.minX + 1,
                      "back, the name, More, in that order: \(back), \(title.frame), \(more.frame)")
        XCTAssertTrue(title.label.contains(room), "the room's whole name, to VoiceOver: \(title.label)")
        XCTAssertFalse(title.label.contains("2 people"), "no line under the name: \(title.label)")
        for id in ["call-start", "reading-view", "room-search"] {
            XCTAssertFalse(app.buttons[id].exists, "\(id): not in the bar, but in \"More\"")
        }

        // "More": the call, the reading view, the search, the room's info, in that order.
        let items = ["more-call", "more-reading", "more-search", "more-info"].map { app.buttons[$0] }
        tap(more, until: items[3], "\"More\"")
        settle()
        shot("large-bar-more")
        XCTAssertEqual(items.map(\.label), ["Start a call", "Reading view", "Search", "Room info"])
        let tops = items.map(\.frame.minY)
        XCTAssertEqual(tops, tops.sorted(), "the items in their order: \(tops)")

        // The reading view, on and off again.
        items[1].tap()
        XCTAssertTrue(element("reading-entry").waitForExistence(timeout: 30), "the reading view")
        tap(more, until: items[1], "\"More\" again")
        note("large: the reading view's item, on: \(items[1].value ?? "-"), selected \(items[1].isSelected)")
        items[1].tap()
        XCTAssertTrue(element("reading-entry").waitForNonExistence(timeout: 30), "the reading view, off again")

        // The search, and back.
        tap(more, until: items[2], "\"More\" again")
        items[2].tap()
        XCTAssertTrue(element("search").waitForExistence(timeout: 30), "the search of this conversation")
        self.back()
        XCTAssertTrue(more.waitForExistence(timeout: 30), "the conversation again")

        // The room's info, and back; and the name leads there too, as at the usual sizes.
        tap(more, until: items[3], "\"More\" again")
        items[3].tap()
        XCTAssertTrue(element("people-row").waitForExistence(timeout: 30), "the room's info")
        XCTAssertEqual(element("room-name").label, room, "the room's whole name in its info")
        self.back()
        XCTAssertTrue(more.waitForExistence(timeout: 30), "the conversation again")
        touch(title, until: element("people-row"), "the room's info, from its name")
    }
}
