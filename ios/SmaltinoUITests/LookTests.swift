import XCTest

/// How the app looks, as chosen in the settings: a typeface for the interface and another
/// for conversations, and black with every surface of the app's own pure black.
final class LookTests: RoomTest {
    /// Every screen pictured is looked over for accessibility as well (Audit.swift).
    override var audited: Bool { true }

    /// Chooses `face` in the list that drops down from the choice the tests know as `id`
    /// (`font-interface` or `font-chat`), and waits until the choice says it.
    private func choose(_ face: String, in id: String) {
        let choice = element(id)
        reach(choice, "the choice \(id)")
        tap(choice, until: app.buttons[face], "the typefaces to choose from")
        app.buttons[face].tap()
        let chosen = element("\(id)-chosen")
        let said = XCTNSPredicateExpectation(predicate: NSPredicate(format: "label == %@", face), object: chosen)
        XCTAssertEqual(XCTWaiter().wait(for: [said], timeout: 10), .completed, "\(face), chosen for \(id)")
    }

    /// The colours along the line across the screen at the height of `element`'s middle,
    /// from its left edge to 32 points in: the ground beside a list's rows, and the start of
    /// the row `element` is (where only its own ground is, before what is written in it,
    /// which begins some 36 points in); or beside a search (SearchField), the ground of its
    /// capsule before its magnifying glass, 12 points in. Only `to` points in, for a row of a
    /// flat list whose drawing begins 16 points in.
    private func colours(beside element: XCUIElement, to: CGFloat = 32) -> [(red: Int, green: Int, blue: Int)] {
        let screen = XCUIScreen.main.screenshot().image
        return stride(from: 2.0, through: to, by: 2.0).map { colour(at: CGPoint(x: $0, y: element.frame.midY), in: screen) }
    }

    /// iOS's dark greys, which its grouped lists and its sheets are drawn in where dark.
    private func isIOSDarkGrey(_ colour: (red: Int, green: Int, blue: Int)) -> Bool {
        (24...50).contains(colour.red) && abs(colour.green - colour.red) < 4 && abs(colour.blue - colour.red) < 6
    }

    /// iOS's dark greys, by their touch of blue (#1C1C1E, its fills over black): not the grey
    /// of no colour that black's own surfaces are, as a search's capsule is.
    private func isIOSBluishGrey(_ colour: (red: Int, green: Int, blue: Int)) -> Bool {
        isIOSDarkGrey(colour) && colour.blue - colour.red >= 2
    }

    /// Sees that along the line beside `element` there is the pure black of the page and the
    /// near black of its rows (Palette.raised, 0x11, give or take what the picture's colours
    /// make of it), and none of iOS's dark grey; beside a search (`search`), the ground of its
    /// capsule instead: black's surface-container-high, a grey of no colour (0x1A; 0x22 while
    /// it has the keyboard), and none of iOS's bluish grey. A picture of it is kept as `picture`.
    private func black(beside element: XCUIElement, search: Bool = false, _ what: String, _ picture: String) async throws {
        var seen: [(red: Int, green: Int, blue: Int)] = []
        let near = { (colour: (red: Int, green: Int, blue: Int)) in
            [colour.red, colour.green, colour.blue].allSatisfy { (14...20).contains($0) }
        }
        let capsule = { (colour: (red: Int, green: Int, blue: Int)) in
            [0x1A, 0x22].contains { ground in [colour.red, colour.green, colour.blue].allSatisfy { abs($0 - ground) <= 2 } }
                && abs(colour.blue - colour.red) <= 1
        }
        let until = Date().addingTimeInterval(20)
        repeat {
            seen = colours(beside: element)
            let grounds = search ? seen.contains(where: capsule) && !seen.contains(where: isIOSBluishGrey)
                : seen.contains(where: near) && !seen.contains(where: isIOSDarkGrey)
            if seen.contains(where: { $0 == (0, 0, 0) }) && grounds {
                shot(picture)
                return
            }
            notNowToSavingThePassword(seconds: 0)
            try await Task.sleep(for: .milliseconds(500))
        } while Date() < until
        shot(picture)
        XCTFail("\(what): along the line beside it \(seen.map { "\($0.red),\($0.green),\($0.blue)" })")
    }

    /// Keep the screenshot even if the primary label fails its contrast check.
    private func blackShot(_ name: String, primary: (id: String, label: String)?) {
        guard auditing, let primary else {
            shot(name)
            return
        }
        let matches = app.buttons.matching(identifier: primary.id)
        let button = matches.element
        guard matches.firstMatch.waitForExistence(timeout: 15), matches.count == 1,
              button.identifier == primary.id, button.label == primary.label, button.isEnabled else {
            shot(name)
            XCTFail("Expected one active \(primary.label) button")
            return
        }
        let frame = button.frame
        var captured: XCUIScreenshot?
        _ = shot(name) { picture in
            captured = picture
            return true
        }
        guard let captured else {
            XCTFail("Missing picture of \(primary.id)")
            return
        }
        let scene = AuditScene(app, captured)
        guard !frame.isEmpty, scene.inSight(frame), button.isHittable, button.isEnabled,
              button.label == primary.label, button.frame == frame else {
            XCTFail("Expected \(primary.label) wholly in view at \(frame)")
            return
        }
        // Inside the rounded end, before the first letter.
        let fill = colour(at: CGPoint(x: frame.minX + 6, y: frame.midY), in: captured.image)
        let gold = Colour(red: 0xF3, green: 0xBD, blue: 0x6E)
        XCTAssertTrue(Colour(red: fill.red, green: fill.green, blue: fill.blue).near(gold), "\(primary.id) primary fill \(fill)")
        checkPrimaryLabel(primary.id, frame: frame, in: scene)
    }

    /// Sees that the line beside `element` is pure black all along (`to` points in): a ground
    /// with no row on it, or the rows of a flat list, which have none of their own. Within
    /// `noise` of black where a sheet's own edge crosses the line (none of iOS's dark grey,
    /// which begins at 24). A picture of it is kept as `picture`.
    private func ground(beside element: XCUIElement, to: CGFloat = 32, noise: Int = 0,
                        _ what: String, _ picture: String, primary: (id: String, label: String)? = nil) async throws {
        var seen: [(red: Int, green: Int, blue: Int)] = []
        let until = Date().addingTimeInterval(20)
        repeat {
            seen = colours(beside: element, to: to)
            if seen.allSatisfy({ max($0.red, $0.green, $0.blue) <= noise }) {
                blackShot(picture, primary: primary)
                return
            }
            notNowToSavingThePassword(seconds: 0)
            try await Task.sleep(for: .milliseconds(500))
        } while Date() < until
        shot(picture)
        XCTFail("\(what): along the line beside it \(seen.map { "\($0.red),\($0.green),\($0.blue)" })")
    }

    /// Black: the room's info and its pages, a new conversation's sheet and the account's
    /// security, all on pure black, their rows only just lighter, as on Android (Theme.kt,
    /// `BlackColors`). Dark has iOS's dark grey there.
    func testBlackHasEveryPageAndSheetOnPureBlack() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "noa\(run)"
        let noa = try await lab.register(me, "noa-secret-1", signedIn: true)
        let ivo = try await lab.register("ivo\(run)", "ivo-secret-1", signedIn: true)
        let uma = try await lab.register("uma\(run)", "uma-secret-1", signedIn: true)
        let room = "Darkroom \(run)"
        let roomId = try await ivo.createRoom(named: room, invite: [noa.userId, uma.userId])
        try await noa.join(roomId)
        try await uma.join(roomId)
        try await ivo.send("the safelight is on", to: roomId)

        signIn(lab, me, "noa-secret-1")
        XCTAssertTrue(app.buttons["room \(room)"].waitForExistence(timeout: 60), "the room, in the list")

        // Dark: a sheet is iOS's dark grey.
        appearance("Dark")
        let plus = app.buttons["start"]
        tap(plus, until: app.buttons["start-room"], "what the + starts")
        app.buttons["start-room"].tap()
        let name = element("room-name")
        XCTAssertTrue(name.waitForExistence(timeout: 30), "a new room's sheet")
        try await Task.sleep(for: .seconds(1))
        XCTAssertTrue(colours(beside: name).contains(where: isIOSDarkGrey), "iOS's dark grey in a dark sheet")
        shot("dark-new-room")
        app.buttons["cancel"].tap()
        XCTAssertTrue(name.waitForNonExistence(timeout: 10), "the sheet, gone")

        // Black: the same sheet on pure black, its rows only just lighter.
        appearance("Black")
        tap(plus, until: app.buttons["start-room"], "what the + starts")
        app.buttons["start-room"].tap()
        XCTAssertTrue(name.waitForExistence(timeout: 30), "a new room's sheet")
        try await black(beside: name, "a new room's sheet on pure black", "black-new-room")
        inTheBar(app.buttons["create-room"], wayOut: app.buttons["cancel"], "creating the room, from the bar on black")
        app.buttons["cancel"].tap()
        XCTAssertTrue(name.waitForNonExistence(timeout: 10), "the sheet, gone")

        // The room's info, and the people in it.
        tap(app.buttons["room \(room)"], until: message("the safelight is on"), "Ivo's message")
        touch(app.buttons["room-title"], until: element("files-row"), "the room's info")
        try await black(beside: element("files-row"), "the room's info on pure black", "black-room-info")
        tap(element("people-row"), until: element("people-search"), "the people in the room")
        try await black(beside: element("people-search"), search: true, "the people on pure black", "black-room-people")
        back()
        tap(element("room-settings"), until: element("joining-invited"), "the room's settings")
        try await black(beside: element("joining-invited"), "the room's settings on pure black", "black-room-settings")
        back()
        back()
        back()

        // The account's security, a sheet of its own that is no list: its ground pure black.
        openSettings("security")
        tap(element("security"), until: app.buttons["security-close"], "the account's security")
        try await eventually("the account's security on pure black") {
            let ground = self.colour(at: CGPoint(x: 3, y: self.app.windows.firstMatch.frame.midY))
            return ground == (0, 0, 0)
        }
        blackShot("black-security", primary: ("create-recovery-key", "Create recovery key"))
    }

    /// Black reaches what was left as iOS draws it: a message's actions and every emoji for a
    /// reaction, the picker under the box (emoji, GIFs, an emoji of one's own) and letting a
    /// new device in by a QR code. Each on pure black, its rows and fields only just lighter
    /// (a message's actions are a flat sheet: its rows on the black itself). Dark has iOS's
    /// dark grey in a message's actions.
    func testBlackHasAMessagesActionsTheBoxsPickersAndQrSignInOnPureBlack() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "noa\(run)"
        let noa = try await lab.register(me, "noa-secret-1", signedIn: true)
        let ivo = try await lab.register("ivo\(run)", "ivo-secret-1", signedIn: true)
        let room = "Contact sheet \(run)"
        let roomId = try await ivo.createRoom(named: room, invite: [noa.userId])
        try await noa.join(roomId)
        try await ivo.send("the prints are drying", to: roomId)

        // (GIFs from a stand-in for Giphy: a build for the tests has no key.)
        app.launchArguments += ["--giphy-stand-in"]
        signIn(lab, me, "noa-secret-1")
        XCTAssertTrue(app.buttons["room \(room)"].waitForExistence(timeout: 60), "the room, in the list")
        let said = message("the prints are drying")

        // Dark: a message's actions are iOS's dark grey.
        appearance("Dark")
        tap(app.buttons["room \(room)"], until: said, "Ivo's message")
        press(said, until: element("action-reply"), "what can be done with the message")
        try await Task.sleep(for: .seconds(1))
        XCTAssertTrue(colours(beside: element("action-reply")).contains(where: isIOSDarkGrey), "iOS's dark grey in a message's actions")
        shot("dark-message-actions")
        element("action-copy").tap()
        XCTAssertTrue(element("action-reply").waitForNonExistence(timeout: 10), "the actions, gone")
        back()

        // Black: the same on pure black, a flat sheet whose rows are on the ground itself
        // (before their drawings, 16 points in); and every emoji for a reaction, a sheet that
        // is no list, on pure black with its field just lighter.
        appearance("Black")
        tap(app.buttons["room \(room)"], until: said, "Ivo's message again")
        press(said, until: element("action-reply"), "what can be done with the message, again")
        try await ground(beside: element("action-reply"), to: 14, noise: 20, "a message's actions on pure black", "black-message-actions")
        tap(element("react-more"), until: element("emoji-search"), "every emoji, for a reaction")
        try await black(beside: element("emoji-search"), search: true, "every emoji for a reaction on pure black", "black-reaction-emoji")
        app.buttons["grinning face"].firstMatch.tap()
        XCTAssertTrue(element("emoji-search").waitForNonExistence(timeout: 10), "the emoji and the actions, gone")
        try await eventually("the reaction at Ivo's side") {
            try await ivo.events(in: roomId).contains { event in
                let relation = (event["content"] as? [String: Any])?["m.relates_to"] as? [String: Any]
                return relation?["key"] as? String == "😀"
            }
        }

        // The picker under the box: its ground pure black, its fields to search just lighter;
        // and the sheet for an emoji of one's own.
        tap(element("emoji-button"), until: element("tab-Emoji"), "the picker under the box")
        try await ground(beside: element("tab-Emoji"), "the picker's tabs on pure black", "black-picker-tabs")
        try await black(beside: element("emoji-search"), search: true, "the picker's emoji on pure black", "black-picker-emoji")
        tap(element("add-emoji"), until: element("emoji-name"), "the sheet for an emoji of one's own")
        try await black(beside: element("emoji-name"), "an emoji of one's own on pure black", "black-add-emoji")
        app.navigationBars["Add emoji"].buttons["Cancel"].tap()
        XCTAssertTrue(element("emoji-name").waitForNonExistence(timeout: 10), "that sheet, gone")
        tap(element("tab-GIFs"), until: element("gif-search"), "the picker's GIFs")
        try await black(beside: element("gif-search"), search: true, "the picker's GIFs on pure black", "black-picker-gifs")
        element("tab-Emoji").tap()
        element("emoji-button").tap()
        XCTAssertTrue(element("tab-Emoji").waitForNonExistence(timeout: 10), "the picker, put away")
        back()

        // Letting a new device in by a QR code: a screen of its own that is no list.
        openSettings("devices")
        XCTAssertTrue(app.buttons["link-device-open"].waitForExistence(timeout: 60), "the devices, with the way to link one")
        app.buttons["link-device-open"].tap()
        XCTAssertTrue(app.buttons["link-show"].waitForExistence(timeout: 15), "the way to show a code")
        try await ground(beside: app.buttons["link-show"], "linking a device on pure black", "black-link-device",
                         primary: ("link-scan", "Scan its code"))
        app.buttons["qr-cancel"].tap()
        XCTAssertTrue(app.buttons["link-device-open"].waitForExistence(timeout: 15), "the devices again")
    }

    /// Black reaches three more sheets of the app's own: a place to send, from the + beside
    /// the box; a day to go to, from a day's line; and who ask to join, for her who may let
    /// them in. Each on pure black, the last one's rows only just lighter.
    func testBlackHasAPlaceADayAndWhoAskToJoinOnPureBlack() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "noa\(run)"
        let noa = try await lab.register(me, "noa-secret-1", signedIn: true)
        let ivo = try await lab.register("ivo\(run)", "ivo-secret-1", signedIn: true)
        let uma = try await lab.register("uma\(run)", "uma-secret-1", signedIn: true)
        let room = "Enlarger \(run)"
        let roomId = try await ivo.createRoom(named: room, invite: [noa.userId])
        try await noa.join(roomId)
        try await ivo.promote(noa.userId, in: roomId)
        try await ivo.setState("m.room.join_rules", ["join_rule": "knock"], in: roomId)
        try await ivo.send("the easel is set", to: roomId)

        signIn(lab, me, "noa-secret-1")
        XCTAssertTrue(app.buttons["room \(room)"].waitForExistence(timeout: 60), "the room, in the list")
        appearance("Black")
        tap(app.buttons["room \(room)"], until: message("the easel is set"), "Ivo's message")

        // A place to send: a sheet that is no list, its ground pure black beside its buttons.
        openAttachPanel(until: element("attach-location"), "what can be attached")
        element("attach-location").tap()
        XCTAssertTrue(element("map").waitForExistence(timeout: 30), "the map")
        let asked = XCUIApplication(bundleIdentifier: "com.apple.springboard").buttons["Allow While Using App"]
        if asked.waitForExistence(timeout: 5) {
            asked.tap()
            _ = asked.waitForNonExistence(timeout: 10)
        }
        try await ground(beside: app.buttons["send-place"], "a place to send on pure black", "black-place")
        app.navigationBars["Location"].buttons["Cancel"].tap()
        XCTAssertTrue(element("map").waitForNonExistence(timeout: 10), "the place's sheet, gone")

        // A day to go to, from the day's line: iOS's calendar on pure black.
        tap(app.buttons["day-line"], until: app.buttons["Choose a date…"], "where to go from a day's line")
        app.buttons["Choose a date…"].tap()
        let go = app.buttons["date-go"]
        XCTAssertTrue(go.waitForExistence(timeout: 10), "the day to choose")
        // (Beside the calendar's middle: its first column of days begins some 45 points in.)
        let calendar = app.datePickers.firstMatch
        XCTAssertTrue(calendar.waitForExistence(timeout: 10), "iOS's calendar")
        try await ground(beside: calendar, "a day to go to on pure black", "black-day")
        app.navigationBars["Go to a date"].buttons["Cancel"].tap()
        XCTAssertTrue(go.waitForNonExistence(timeout: 10), "the day's sheet, gone")

        // Who ask to join: a list, its rows only just lighter.
        try await uma.askToJoin(roomId, saying: "I can bring the trays")
        XCTAssertTrue(element("join-requests").waitForExistence(timeout: 60), "who ask, over the conversation")
        tap(app.buttons["join-requests-view"], until: app.navigationBars["Asking to join"], "who ask, and why")
        let why = element("join-request-reason")
        XCTAssertTrue(why.waitForExistence(timeout: 30), "why Uma asks")
        XCTAssertEqual(why.label, "“I can bring the trays”")
        try await black(beside: why, "who ask to join on pure black", "black-join-requests")
        // Refusing: red words, never a red ground, before letting in, which ends the line.
        let refuse = app.buttons["refuse"]
        answers(refuse, then: app.buttons["let-in"], "the answers to who asks to join")
        redWords(refuse, "refusing who asks to join")
        app.buttons["join-requests-close"].tap()
        XCTAssertTrue(why.waitForNonExistence(timeout: 10), "the list, gone")
    }

    /// iOS's calendar of a day to go to (from a day's line in the conversation), in light,
    /// dark and black. The day chosen reads on iOS's fill of it at 4.5:1 or more, today or
    /// not: iOS writes white over the accent when today is the day chosen, whatever the
    /// accent, and over the gold by night that was 1.7:1 until the calendar took
    /// `Palette.accentUnderWhite` for it then (pairs.json's `white`). Today stays marked: in
    /// the accent and readable (3:1, its digits being large text) while another day is chosen,
    /// and filled with a colour of the accent's, not a grey, while it is. So after a day of
    /// the month before and back, after Cancel (the calendar opens on today again) and with
    /// Go (the room's first day). Each look kept as pictures (`calendar-…`), every finding
    /// said together at the end. The same calendar opens from the date fields of the forms
    /// (`formCalendars`): the export's first and last day, and the search's days. There the
    /// day chosen is measured as here, and so are the field's words, closed and with its
    /// calendar open: 4.5:1 or more on the field's ground in every look. (iOS's compact date
    /// picker wrote them in the calendar's accent while it was open: with the theme's own,
    /// today chosen in the calendar went to 1.7:1 by night; with the accent that holds white,
    /// the field's words went to 1.9-3.0:1 by night.)
    func testTheDayChosenInTheCalendarInEachLook() async throws {
        try await calendarDays(larger: false)
    }

    /// The same at a large accessibility size of text (AX L), where iOS draws the calendar's
    /// digits larger: the day chosen, another day and back to today, in each look; and the
    /// export's last day, whose date stands under its name there and whose calendar comes as
    /// a sheet.
    func testTheDayChosenInTheCalendarAtALargeTextSize() async throws {
        try await calendarDays(larger: true)
    }

    private func calendarDays(larger: Bool) async throws {
        let lab = try Lab()
        let me = "clay" + Lab.run
        let author = try await lab.register(me, "clay-secret-1", signedIn: true)
        let room = "Firings " + Lab.run
        let roomId = try await author.createRoom(named: room, invite: [])
        try await author.send("the glaze is ready", to: roomId)
        // For the forms' calendars, a room of its own, encrypted: the search of one is the
        // device's, which always takes days (a server's, only where it says it does).
        let sealed = "Kilns " + Lab.run
        _ = try await lab.call("POST", "/_matrix/client/v3/createRoom", [
            "name": sealed, "preset": "private_chat",
            "initial_state": [["type": "m.room.encryption", "state_key": "", "content": ["algorithm": "m.megolm.v1.aes-sha2"]]],
        ], token: author.token)
        if larger {
            app.launchArguments += ["-UIPreferredContentSizeCategoryName", "UICTContentSizeCategoryAccessibilityL"]
        }
        signIn(lab, me, "clay-secret-1")
        let row = app.buttons["room \(room)"]
        XCTAssertTrue(row.waitForExistence(timeout: 60), "the room, in the list")

        let calendar = Calendar.current
        let today = calendar.startOfDay(for: .now)
        // (The calendar's days: in the conversation's sheet, or in the popover of a form's
        // date field, whatever else of the form is a date picker.)
        let days = app.datePickers.collectionViews.firstMatch
        let cancel = app.navigationBars["Go to a date"].buttons["Cancel"]
        let go = app.buttons["date-go"]
        let named = larger ? "calendar-larger" : "calendar"
        var findings: [String] = []
        // The month the calendar shows.
        var shown = today

        // As in RoomInfoTests, a day by its English month and its number as a word of its own.
        func month(_ date: Date) -> String {
            date.formatted(Date.FormatStyle().month(.wide).locale(Locale(identifier: "en")))
        }
        func cell(_ date: Date) -> XCUIElement {
            let number = calendar.component(.day, from: date)
            let query = days.buttons.matching(NSPredicate(format: "label CONTAINS %@ AND label MATCHES %@",
                                                          month(date), "(?s).*\\b\(number)\\b.*"))
            XCTAssertTrue(query.firstMatch.waitForExistence(timeout: 10), "\(month(date)) \(number) in the calendar")
            XCTAssertEqual(query.count, 1, "one \(month(date)) \(number) in the month shown")
            return query.firstMatch
        }
        func open() {
            tap(app.buttons["day-line"], until: app.buttons["Choose a date…"], "where to go from a day's line")
            app.buttons["Choose a date…"].tap()
            XCTAssertTrue(days.waitForExistence(timeout: 10), "iOS's calendar")
            XCTAssertTrue(go.exists && cancel.exists, "Go and Cancel")
            shown = today
        }
        func turn(_ by: Int) {
            let arrow = app.buttons[by < 0 ? "Previous Month" : "Next Month"]
            XCTAssertTrue(arrow.waitForExistence(timeout: 10) && arrow.isEnabled && arrow.isHittable,
                          "the \(by < 0 ? "previous" : "next") month, to be touched")
            arrow.tap()
            shown = calendar.date(byAdding: .month, value: by, to: shown) ?? shown
            settle()
        }
        func choose(_ date: Date) {
            let day = cell(date)
            XCTAssertTrue(day.isEnabled && day.isHittable, "\(day.label), to be chosen")
            day.tap()
        }
        // A day before today in its month (none on the first), and the 15th of the month before.
        let past = calendar.component(.day, from: today) > 1 ? calendar.date(byAdding: .day, value: -1, to: today) : nil
        var before = calendar.dateComponents([.year, .month], from: calendar.date(byAdding: .month, value: -1, to: today) ?? today)
        before.day = 15
        let monthBefore = try XCTUnwrap(calendar.date(from: before))

        func chroma(_ colour: UInt32) -> Int {
            let channels = [Int(colour >> 16 & 0xFF), Int(colour >> 8 & 0xFF), Int(colour & 0xFF)]
            return channels.max()! - channels.min()!
        }
        func hex(_ colour: UInt32) -> String { String(format: "%06X", colour) }
        // A day as XCTest frames it, a tenth in from each edge: its digits and, around them,
        // iOS's fill of it (a disk, or at large sizes a rounded square), which is the colour
        // most of it has; or the sheet's ground, for a day that has none.
        func digits(_ rect: CGRect) -> CGRect {
            rect.insetBy(dx: rect.width * 0.1, dy: rect.height * 0.1)
        }
        // Its middle, well within the fill: the digits and the fill alone. The frame reaches
        // past the fill's edge, and there the sheet's ground, further from a light fill than
        // white digits are, was taken for the digits (today chosen, white on the gold by
        // night at 1.7:1, measured as the sheet's 222222 on it at 9.3:1).
        func middle(_ rect: CGRect) -> CGRect {
            let half = min(rect.width, rect.height) * 0.22
            return CGRect(x: rect.midX - half, y: rect.midY - half, width: 2 * half, height: 2 * half)
        }

        // Whether two frames are one, to the point: in a sheet half up the days' frames are
        // not whole pixels, and a snapshot and a query can differ in the last digits.
        func same(_ one: CGRect, _ other: CGRect?) -> Bool {
            guard let other else { return false }
            return abs(one.minX - other.minX) < 1 && abs(one.minY - other.minY) < 1
                && abs(one.width - other.width) < 1 && abs(one.height - other.height) < 1
        }
        // One picture: the day chosen, today, and a plain day beside them, as they are drawn.
        // (`popover`: the calendar of a form's date field, which stands over the bars of
        // the page or sheet under it: in sight where it is on the screen.)
        func measure(_ name: String, chosen: Date, _ look: String, popover: Bool = false) throws {
            settle()
            XCTAssertTrue(calendar.isDateInToday(today), "midnight crossed during the calendar test")
            let what = "\(named)-\(name)-\(look)"
            func buttons(_ node: XCUIElementSnapshot) -> [XCUIElementSnapshot] {
                node.elementType == .button ? [node] : node.children.flatMap { buttons($0) }
            }
            let grid = buttons(try days.snapshot()).filter { $0.label.contains(month(shown)) }
            let todayShown = calendar.isDate(today, equalTo: shown, toGranularity: .month)
            let todayChosen = calendar.isDate(chosen, inSameDayAs: today)
            let todayAt = todayShown ? cell(today).frame : nil
            let chosenAt = calendar.isDate(chosen, equalTo: shown, toGranularity: .month) ? cell(chosen).frame : nil
            var capture: XCUIScreenshot?
            _ = shot(what) { picture in
                capture = picture
                return true
            }
            let scene = AuditScene(app, try XCTUnwrap(capture))
            let window = app.windows.firstMatch.frame
            func seen(_ frame: CGRect) -> Bool { popover ? window.contains(frame) : scene.inSight(frame) }
            // A day neither chosen nor today, whole on screen: the sheet's ground, and its digits.
            // (One that cannot be chosen where none can, as the search's last day while its
            // first is today: the ground is the same.)
            let plainDays = grid.filter { !same($0.frame, chosenAt) && !same($0.frame, todayAt) && seen($0.frame) }
            guard let plain = plainDays.first(where: \.isEnabled) ?? plainDays.first,
                  let ground = scene.colours(in: digits(plain.frame), minimumPixels: 8) else {
                findings.append("\(what): no plain day to measure in \(grid.map(\.label))")
                return
            }
            note("\(what) plain \(plain.label) at \(plain.frame): \(hex(ground.ink)) on \(hex(ground.ground)), \(ground.ratio)")
            if let chosenAt {
                if !seen(chosenAt) { findings.append("\(what): the day chosen out of sight at \(chosenAt)") }
                guard let disk = scene.colours(in: digits(chosenAt), minimumPixels: 8),
                      let inner = scene.colours(in: middle(chosenAt), minimumPixels: 8) else {
                    findings.append("\(what): nothing measured of the day chosen at \(chosenAt)")
                    return
                }
                // (The fill from the whole day, most of which it is; its digits' contrast from
                // the middle, where nothing else is: whichever of the two most of it has.)
                let apart = AuditScene.ratio(disk.ground, ground.ground)
                let line = "\(what) chosen \(todayChosen ? "today" : "day") at \(chosenAt): \(hex(inner.ink)) and \(hex(inner.ground)), \(inner.ratio); its fill \(hex(disk.ground)) \(apart):1 from the ground, chroma \(chroma(disk.ground))"
                note(line)
                if inner.ratio < 4.5 { findings.append("\(line): the digits under 4.5:1") }
                if apart < 1.5 { findings.append("\(line): no fill that stands out from the ground") }
                if todayChosen && chroma(disk.ground) < 40 { findings.append("\(line): today chosen, not filled in the accent") }
            }
            if let todayAt, !todayChosen {
                guard let mark = scene.colours(in: digits(todayAt), minimumPixels: 8) else {
                    findings.append("\(what): nothing measured of today at \(todayAt)")
                    return
                }
                // (Its digits in the accent on a faint fill of it: whichever of the two most of
                // it has, the digits being larger at large sizes.)
                let accent = max(chroma(mark.ink), chroma(mark.ground))
                let line = "\(what) today marked at \(todayAt): \(hex(mark.ink)) on \(hex(mark.ground)), \(mark.ratio), chroma \(accent)"
                note(line)
                if mark.ratio < 3 || accent < 40 { findings.append("\(line): today not marked readably in the accent") }
            }
            // iOS's selected trait, where it says one: on the day chosen alone.
            let selected = grid.filter(\.isSelected)
            if !selected.isEmpty && !(selected.count == 1 && same(selected[0].frame, chosenAt)) {
                findings.append("\(what): selected says \(selected.map { "\($0.label) at \($0.frame)" }), the day chosen is at \(String(describing: chosenAt))")
            }
        }

        // The date of a form's date field, as the field shows it, closed or with its calendar
        // open: the contrast of its words on the field's ground, 4.5:1 or more; says where the
        // field stands. The day's capsule stands at the end of the row (a button, DateField.swift),
        // as high as its words: a band across the row's later half, a fifth of its height above
        // and below its middle, is mostly the capsule, its ground, and its words, whatever of the
        // row's ground it takes in beside them. (While a popover is open, what is under it may be
        // hidden from XCTest: then where the field stood closed, `closed`, which a popover beside
        // it does not move.)
        @discardableResult
        func field(_ picker: String, _ what: String, closed: CGRect? = nil) -> CGRect? {
            let row = element(picker)
            guard let frame = row.exists ? row.frame : closed else {
                findings.append("\(what): no date to measure in the field \(picker)")
                return nil
            }
            let middle = CGRect(x: frame.midX, y: frame.midY - frame.height * 0.2, width: frame.width / 2 - 24, height: frame.height * 0.4)
            var capture: XCUIScreenshot?
            _ = shot(what) { picture in
                capture = picture
                return true
            }
            guard let capture, let words = AuditScene(app, capture).colours(in: middle, minimumPixels: 8) else {
                findings.append("\(what): nothing measured of the field \(picker) at \(frame)")
                return frame
            }
            let line = "\(what) field \(picker) at \(frame)\(row.exists ? "" : " (as closed)"): \(hex(words.ink)) on \(hex(words.ground)), \(words.ratio)"
            note(line)
            if words.ratio < 4.5 { findings.append("\(line): the date under 4.5:1") }
            return frame
        }
        // A form's date field (`picker`, holding `holds`): its calendar opened from the date at
        // its row's end (as the export's test chooses a day), measured as the conversation's
        // is, with today chosen, another day where `another` and today again, and closed with a
        // touch beside it; the field's date measured closed and open. At the large size the
        // calendar comes as a sheet over the form, closed with its Done (DateField.swift).
        func formDate(_ picker: String, holds: Date, another: Bool, _ look: String) throws {
            let row = element(picker)
            XCTAssertTrue(row.waitForExistence(timeout: 10), "the date field \(picker)")
            reach(row, "the date field \(picker)")
            // (At the large size the day stands under the field's name: its words are measured
            // at the usual size, in the same colours.)
            let closed = larger ? nil : field(picker, "\(named)-\(picker)-closed-\(look)")
            row.tap()
            XCTAssertTrue(days.waitForExistence(timeout: 10), "iOS's calendar of \(picker)")
            shown = holds
            let popover = !larger
            try measure(picker, chosen: holds, look, popover: popover)
            if popover { field(picker, "\(named)-\(picker)-open-\(look)", closed: closed) }
            if another, calendar.isDate(holds, inSameDayAs: today), let past {
                choose(past)
                try measure("\(picker)-past", chosen: past, look, popover: popover)
                choose(today)
                try measure("\(picker)-today-again", chosen: today, look, popover: popover)
            }
            if popover {
                // (Beside it, not in the middle of the region that dismisses it: the popover
                // stands there.)
                touchBesidePopover()
            } else {
                let done = app.buttons["\(picker)-done"]
                XCTAssertTrue(done.exists && done.isHittable, "Done, over the calendar of \(picker)")
                done.tap()
            }
            XCTAssertTrue(days.waitForNonExistence(timeout: 10), "iOS's calendar of \(picker), closed")
        }
        // The forms' calendars, in the encrypted room: the export's last day (today) and first
        // day (a month back), then the search's first and last day between two (both today, the
        // last unable to go past the first). At the large size the export's last day alone.
        func formCalendars(_ look: String) throws {
            tap(app.buttons["room \(sealed)"], until: element("composer"), "the encrypted room")
            touch(app.buttons["room-title"], until: element("people-row"), "the room's info")
            app.swipeUp()
            reach(element("export-room"), "the way to export the conversation")
            touch(element("export-room"), until: element("export-go"), "the export's form")
            reach(element("export-period-some"), "only a period")
            element("export-period-some").tap()
            XCTAssertTrue(element("export-last-day").waitForExistence(timeout: 10), "the first and the last day")
            try formDate("export-last-day", holds: today, another: true, look)
            if !larger {
                let monthAgo = calendar.date(byAdding: .month, value: -1, to: .now) ?? today
                try formDate("export-first-day", holds: monthAgo, another: false, look)
            }
            app.navigationBars["Export conversation"].buttons["cancel"].tap()
            XCTAssertTrue(element("export-go").waitForNonExistence(timeout: 10), "the export's form, gone")
            back()
            if larger {
                back()
                return
            }
            tap(app.buttons["room-search"], until: element("search"), "the search of this conversation")
            let between = app.buttons["search-between"]
            tap(element("search-when"), until: between, "what the search's days offer", timeout: 30)
            between.tap()
            XCTAssertTrue(app.buttons["search-days-go"].waitForExistence(timeout: 10), "the two days to choose")
            try formDate("search-days-from", holds: today, another: true, look)
            try formDate("search-days-to", holds: today, another: false, look)
            app.navigationBars["When"].buttons["cancel"].tap()
            XCTAssertTrue(app.buttons["search-days-go"].waitForNonExistence(timeout: 10), "the days' sheet, gone")
            back()
            back()
        }

        for look in ["light", "dark", "black"] {
            if larger {
                // (At this size the settings have a chip for each look, in the segments' order:
                // Choices.swift, `chipsAtLargeText`.)
                openSettings("appearance")
                let chip = element("appearance-\(["system", "light", "dark", "black"].firstIndex(of: look) ?? 0)")
                reach(chip, "the chip for \(look)")
                chip.tap()
                XCTAssertTrue(chip.isSelected, "\(look), chosen")
                closeAccount()
            } else {
                appearance(look.capitalized)
            }
            tap(row, until: message("the glaze is ready"), "the conversation")
            open()
            try measure("today", chosen: today, look)
            if let past {
                choose(past)
                try measure("past", chosen: past, look)
                choose(today)
                try measure("today-again", chosen: today, look)
            }
            if !larger {
                // A day of the month before, and today marked when its month is back.
                turn(-1)
                choose(monthBefore)
                try measure("month-before", chosen: monthBefore, look)
                turn(1)
                try measure("month-back", chosen: monthBefore, look)
                choose(today)
                try measure("month-back-today", chosen: today, look)
                // Another day chosen and cancelled: the calendar opens on today again.
                if let past { choose(past) } else {
                    turn(-1)
                    choose(monthBefore)
                }
                cancel.tap()
                XCTAssertTrue(go.waitForNonExistence(timeout: 10), "the calendar, cancelled")
                open()
                try measure("reopened", chosen: today, look)
            }
            go.tap()
            XCTAssertTrue(go.waitForNonExistence(timeout: 10), "the calendar, gone with Go")
            let start = showing("created the room")
            try await eventually("the room's first day: its start") { start.exists && start.isHittable }
            XCTAssertFalse(element("toast").exists, "nothing went wrong")
            back()
            try formCalendars(look)
        }
        XCTAssertTrue(calendar.isDateInToday(today), "midnight crossed during the calendar test")
        XCTAssertTrue(findings.isEmpty, findings.joined(separator: "\n"))
    }

    /// The grounds are iOS's own in light and dark, and only the accent is the theme's
    /// (design step 9, Q1: neutral grounds on all three apps, the theme's colour for buttons,
    /// links, chosen things, badges): the room list and the conversation white by day and
    /// black by night; a page of cards (the settings, a room's info) and a sheet (a new
    /// room) in iOS's grouped greys, white cards on grey by day, its dark grey by night; not
    /// the theme's own surfaces, and nowhere a warm tint (as the theme's had until 28
    /// November 2026). A count of what is unread is on the
    /// theme's primary, and a row's chevron in the quiet role, not iOS's paler grey.
    /// Black keeps its own (the tests above). Each kept as a picture in light, dark and black
    /// (`step9a-…`), with the search of a room (a word found, marked), the settings, and a
    /// code for parental control set.
    func testTheGroundsAreTheSystemsInLightAndDarkTheAccentTheThemes() async throws {
        // (Every look pictured, and each ground said, even where one before it was not as
        // it should be.)
        continueAfterFailure = true
        let lab = try Lab()
        let run = Lab.run
        let me = "noa\(run)"
        let noa = try await lab.register(me, "noa-secret-1", signedIn: true)
        let ivo = try await lab.register("ivo\(run)", "ivo-secret-1", signedIn: true)
        let room = "Kiln yard \(run)"
        let roomId = try await ivo.createRoom(named: room, invite: [noa.userId])
        try await noa.join(roomId)
        try await ivo.send("the kiln is warm", to: roomId)

        signIn(lab, me, "noa-secret-1")
        let row = app.buttons["room \(room)"]
        XCTAssertTrue(row.waitForExistence(timeout: 60), "the room, in the list")
        var codeSet = false
        for (n, look) in ["light", "dark", "black"].enumerated() {
            // Started again in each look, with something new from Ivo: a count on the row.
            app.terminate()
            try await ivo.send("glaze batch \(n + 1) is in", to: roomId)
            startAgain(in: look)
            let day = look == "light"
            let primary = day ? Colour(red: 0x7E, green: 0x57, blue: 0x0F) : Colour(red: 0xF3, green: 0xBD, blue: 0x6E)

            // The room list: its ground beside the row, before the room's picture; the count at
            // the row's end, under the time, on the primary.
            XCTAssertTrue(row.waitForExistence(timeout: 60), "\(look): the room, in the list")
            try await eventually("\(look): the count of what is unread, on the theme's primary") {
                let frame = row.frame
                return self.anyPixel(in: CGRect(x: frame.maxX - 64, y: frame.midY, width: 60, height: frame.height / 2 - 2)) {
                    $0.near(primary)
                }
            }
            settle()
            flat(beside: row, day: day, look, "the room list")
            shot("step9a-rooms-\(look)")

            // The settings' list: a page of cards; and a page of them.
            openSettings()
            settle()
            cards(beside: element("settings-devices"), inSheet: true, day: day, look, "the settings' list")
            shot("step9a-account-\(look)")
            if day {
                // The advice's button is drawn as high as its words, and touched over 44 points
                // about them, also in a row of the list: a touch 10 points above them does it.
                let act = app.buttons["settings-advice-act"]
                XCTAssertTrue(act.waitForExistence(timeout: 30), "the way to set up recovery, over the settings' list")
                XCTAssertLessThan(act.frame.height, 24, "drawn as high as its words")
                act.coordinate(withNormalizedOffset: .zero).withOffset(CGVector(dx: act.frame.width / 2, dy: -10)).tap()
                let close = app.buttons["security-close"]
                XCTAssertTrue(close.waitForExistence(timeout: 15), "touched above its words, it opens the security's sheet")
                close.tap()
                XCTAssertTrue(close.waitForNonExistence(timeout: 15), "the security's sheet, gone")
                settle()
            }
            openSettings("notifications")
            shot("step9a-settings-\(look)")
            // A code for parental control, set (the second time and after, changed).
            openSettings("parental")
            let way = element(codeSet ? "parental-change-code" : "parental-setup")
            reach(way, "\(look): the way to a code for parental control")
            way.tap()
            for field in ["parental-new-code", "parental-new-code-again"] {
                let box = app.secureTextFields[field]
                XCTAssertTrue(box.waitForExistence(timeout: 30), "\(look): the field \(field)")
                enterWithKeyboard("24680", in: box)
                app.buttons[field == "parental-new-code" ? "parental-next" : "parental-set-code"].tap()
            }
            XCTAssertTrue(element("parental-code-set").waitForExistence(timeout: 30), "\(look): the code set, clearly")
            codeSet = true
            settle()
            shot("step9a-parental-code-set-\(look)")
            app.buttons["parental-done"].tap()
            XCTAssertTrue(element("parental-code-set").waitForNonExistence(timeout: 15), "\(look): the code's sheet, gone")
            closeAccount()

            // A sheet: a new room.
            tap(app.buttons["start"], until: app.buttons["start-room"], "\(look): what the + starts")
            app.buttons["start-room"].tap()
            let name = element("room-name")
            XCTAssertTrue(name.waitForExistence(timeout: 30), "\(look): a new room's sheet")
            settle()
            sheet(beside: name, day: day, look, "a new room's sheet")
            shot("step9a-new-room-\(look)")
            app.buttons["cancel"].tap()
            XCTAssertTrue(name.waitForNonExistence(timeout: 10), "\(look): the sheet, gone")

            // The conversation: its own white or black, as before (LookAlikeTests).
            let said = message("glaze batch \(n + 1) is in")
            tap(row, until: said, "\(look): Ivo's message")
            settle()
            flat(beside: said, to: 10, day: day, look, "the conversation")
            shot("step9a-conversation-\(look)")

            // The room's info: a page of cards, its rows with chevrons.
            touch(app.buttons["room-title"], until: element("files-row"), "\(look): the room's info")
            settle()
            cards(beside: element("files-row"), day: day, look, "the room's info")
            shot("step9a-room-info-\(look)")
            // Only the Notifications heading may fit below the links. Scroll the
            // third choice into view before measuring the seams in a screenshot.
            let standard = element("hear-default"), all = element("hear-all"), mentions = element("hear-mentions")
            reach(mentions, "\(look): the third notification choice")
            settle()
            shot("step9a-notifications-\(look)")
            if standard.isHittable && all.isHittable && mentions.isHittable {
                rowsTouch(from: standard, to: all, "\(look): the default and the first explicit choice")
                rowsTouch(from: all, to: mentions, "\(look): the room's info, how much is heard")
            } else {
                XCTFail("\(look): the first three notification choices must be visible together")
            }
            back()

            // The search of the room: a word found, marked in what was said.
            tap(app.buttons["room-search"], until: element("search"), "\(look): the search of the room")
            enterWithKeyboard("kiln\n", in: element("search"))
            let hit = app.descendants(matching: .any)
                .matching(NSPredicate(format: "identifier == 'hit' AND label CONTAINS %@", "the kiln is warm")).firstMatch
            XCTAssertTrue(hit.waitForExistence(timeout: 30), "\(look): the message found")
            settle()
            shot("step9a-search-messages-\(look)")
            back()
            XCTAssertTrue(said.waitForExistence(timeout: 15), "\(look): back in the conversation")
            back()
            XCTAssertTrue(row.waitForExistence(timeout: 15), "\(look): back at the list")
        }

        // A row's chevron in the quiet role, as Android's and the web's: in black as light as
        // the quiet words (#D3C4B4), not iOS's dim grey (some 80 on its dark ground). (The
        // chevron alone: of the row, the 20 points that end 10 before its end, past any words.)
        openSettings()
        let frame = element("settings-devices").frame
        XCTAssertTrue(anyPixel(in: CGRect(x: frame.maxX - 30, y: frame.midY - 4, width: 20, height: 8)) {
            $0.red + $0.green + $0.blue > 3 * 0xB0
        }, "the chevron of a subject's row in the quiet role, not iOS's dim grey")
        closeAccount()
    }

    /// The colours beside `element` (`colours(beside:)`), each of no colour or bluish as iOS's
    /// greys are: none with a warm tint, as the theme's surfaces had until 28 November 2026
    /// (#FFF8F3, #F8ECDF; #18130B, #251F17), their red above their blue.
    private func neutral(beside element: XCUIElement, to: CGFloat, _ what: String) -> [(red: Int, green: Int, blue: Int)] {
        let seen = colours(beside: element, to: to)
        let warm = seen.filter { $0.red - $0.blue > 3 || abs($0.green - $0.red) > 4 }
        XCTAssertTrue(warm.isEmpty, "\(what): no warm ground beside it, not \(warm.map { "\($0.red),\($0.green),\($0.blue)" })")
        return seen
    }

    /// A page with no cards beside `element`, in a look that is not black: white by day, black
    /// by night, all along. (In black, the black tests have it.)
    private func flat(beside element: XCUIElement, to: CGFloat = 12, day: Bool, _ look: String, _ what: String) {
        guard look != "black" else { return }
        let seen = neutral(beside: element, to: to, "\(look): \(what)")
        let ground = day ? 255 : 0
        XCTAssertTrue(seen.allSatisfy { [$0.red, $0.green, $0.blue].allSatisfy { abs($0 - ground) <= 3 } },
                      "\(look): \(what) on iOS's \(day ? "white" : "black"): \(seen.map { "\($0.red),\($0.green),\($0.blue)" })")
    }

    /// A page of cards beside `element`, a row of a card (from the screen's edge to 28 points
    /// in, before the row's drawing), in a look that is not black: by day iOS's grouped grey
    /// (#F2F2F7) and its white card; by night its dark grey card, on black (or, `inSheet`, on
    /// the sheet's own dark grey).
    private func cards(beside element: XCUIElement, inSheet: Bool = false, day: Bool, _ look: String, _ what: String) {
        guard look != "black" else { return }
        let seen = neutral(beside: element, to: 28, "\(look): \(what)")
        let grouped = { (colour: (red: Int, green: Int, blue: Int)) in
            abs(colour.red - 0xF2) <= 3 && abs(colour.green - 0xF2) <= 3 && abs(colour.blue - 0xF7) <= 3
        }
        let shown = seen.map { "\($0.red),\($0.green),\($0.blue)" }
        if day {
            XCTAssertTrue(seen.contains(where: grouped), "\(look): \(what), iOS's grouped grey beside the card: \(shown)")
            XCTAssertTrue(seen.contains { min($0.red, $0.green, $0.blue) >= 252 }, "\(look): \(what), a white card: \(shown)")
        } else {
            if !inSheet {
                XCTAssertTrue(seen.contains { max($0.red, $0.green, $0.blue) <= 3 }, "\(look): \(what), black beside the card: \(shown)")
            }
            XCTAssertTrue(seen.contains(where: isIOSDarkGrey), "\(look): \(what), iOS's dark grey card: \(shown)")
        }
    }

    /// A sheet beside `element` (its ground at its edge, 14 points in), in a look that is not
    /// black: iOS's own, of no colour or bluish; by night its dark grey.
    private func sheet(beside element: XCUIElement, day: Bool, _ look: String, _ what: String) {
        guard look != "black" else { return }
        let seen = neutral(beside: element, to: 14, "\(look): \(what)")
        if !day {
            XCTAssertTrue(seen.contains(where: isIOSDarkGrey), "\(look): \(what), iOS's dark grey: \(seen.map { "\($0.red),\($0.green),\($0.blue)" })")
        }
    }

    /// Roboto for the interface and Inter for conversations, as an account comes; another
    /// typeface chosen for each, which what is drawn takes at once (seen in how wide one's
    /// name is drawn, and how many lines a message takes), and which is kept over a new
    /// start; and Inter again, as it was.
    func testATypefaceIsChosenForTheInterfaceAndAnotherForConversations() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "ida\(run)"
        let ida = try await lab.register(me, "ida-secret-1", signedIn: true)
        let max = try await lab.register("max\(run)", "max-secret-1", signedIn: true)
        let room = "Type case \(run)"
        let roomId = try await max.createRoom(named: room, invite: [ida.userId])
        try await ida.join(roomId)
        let words = "Set in lead, inked, and pressed onto damp paper, one sheet after another, until the forme is worn down"
        try await max.send(words, to: roomId)

        signIn(lab, me, "ida-secret-1")
        let said = message(words)
        tap(app.buttons["room \(room)"], until: said, "Max's message")
        try await Task.sleep(for: .seconds(1))
        let inInter = said.frame.height
        shot("typeface-conversation-inter")
        back()

        // As an account comes.
        openSettings("account")
        let name = element("own-name-shown")
        let inRoboto = name.frame.width
        XCTAssertGreaterThan(inRoboto, 0, "one's own name")
        shot("typeface-account-roboto")
        openSettings("appearance")
        reach(element("font-chat"), "the typefaces")
        XCTAssertEqual(element("font-interface-chosen").label, "Roboto", "the interface in Roboto, as an account comes")
        XCTAssertEqual(element("font-chat-chosen").label, "Inter", "conversations in Inter")
        shot("typefaces-as-they-come")

        // Roboto Serif for the interface: one's name is drawn wider.
        choose("Roboto Serif", in: "font-interface")
        shot("typefaces-interface-serif")
        openSettings("account")
        try await eventually("one's name, in Roboto Serif") { abs(name.frame.width - inRoboto) > 3 }
        let inSerif = name.frame.width
        shot("typeface-account-serif")

        // Roboto Mono for conversations: each letter as wide as an m, so more lines.
        openSettings("appearance")
        choose("Roboto Mono", in: "font-chat")
        shot("typefaces-chat-mono")
        closeAccount()
        tap(app.buttons["room \(room)"], until: said, "Max's message again")
        try await eventually("the message in Roboto Mono, on more lines") { said.frame.height > inInter + 10 }
        let inMono = said.frame.height
        write("Proof from the box", in: "composer")
        shot("typeface-conversation-mono")

        // Kept over a new start, which comes back to the conversation.
        app.terminate()
        app.launchArguments = ["--mute"]
        app.launch()
        XCTAssertTrue(said.waitForExistence(timeout: 60), "the conversation, after a new start")
        try await eventually("still in Roboto Mono") { abs(said.frame.height - inMono) < 2 }
        back()
        openSettings("account")
        try await eventually("one's name still in Roboto Serif") { abs(name.frame.width - inSerif) < 2 }
        shot("typeface-account-serif-after-a-new-start")
        openSettings("appearance")
        reach(element("font-chat"), "the typefaces")
        XCTAssertEqual(element("font-interface-chosen").label, "Roboto Serif", "kept")
        XCTAssertEqual(element("font-chat-chosen").label, "Roboto Mono", "kept")

        // And as they came.
        choose("Roboto", in: "font-interface")
        choose("Inter", in: "font-chat")
        closeAccount()
        tap(app.buttons["room \(room)"], until: said, "Max's message once more")
        try await eventually("the message in Inter again") { abs(said.frame.height - inInter) < 2 }
        shot("typeface-conversation-inter-again")
    }

    /// The settings as Android's are (ui/Account.kt): the same subjects in the same order, each
    /// page's settings in its order, with its words, and with its kinds of control: switches,
    /// chips for what is heard of and for the language, segments for pictures, light or dark and
    /// the size of text, a list that drops down for each typeface. A chip does what it says: the account hears of conversations of
    /// two only when mentioned, at the server, and of all of them again.
    func testTheSettingsAreAndroidsInItsOrderWordsAndControls() async throws {
        let lab = try Lab()
        let me = "ines\(Lab.run)"
        let ines = try await lab.register(me, "ines-secret-1", signedIn: true)

        signIn(lab, me, "ines-secret-1")
        openSettings("notifications")
        // A chip, touched: mentions and keywords only, in conversations of two.
        let mentions = app.buttons["hearing-one-to-one-mentions"]
        reach(mentions, "the chips for conversations of two")
        XCTAssertTrue(app.buttons["hearing-one-to-one-all"].isSelected, "all messages, as an account comes")
        let allAtFirst = try await ines.hearsAllOfConversationsOfTwo()
        XCTAssertTrue(allAtFirst, "and so at the server")
        mentions.tap()
        try await eventually("mentions and keywords, chosen") { mentions.isSelected }
        XCTAssertFalse(app.buttons["hearing-one-to-one-all"].isSelected, "one chip chosen at a time")
        shot("settings-chips")
        try await eventually("the server hears only of mentions in conversations of two") { try await !ines.hearsAllOfConversationsOfTwo() }
        app.buttons["hearing-one-to-one-all"].tap()
        try await eventually("all messages again, at the server") { try await ines.hearsAllOfConversationsOfTwo() }
        // Three segments for when pictures show.
        openSettings("conversations")
        let shown = app.segmentedControls["show-media"]
        reach(shown, "when pictures show")
        XCTAssertEqual(shown.buttons.count, 3, "three segments for pictures")
        XCTAssertTrue(shown.buttons["Always"].exists && shown.buttons["In private rooms"].exists && shown.buttons["Never"].exists,
                      "Always, In private rooms, Never")
        XCTAssertTrue(shown.buttons["In private rooms"].isSelected, "in private rooms, as an account comes")

        // The subjects, from the top down; then what each page has, with what it says and what
        // kind of control it is. (A build for the simulator has no push: word of that stands
        // for the switch.)
        closeAccount()
        openSettings()
        try await inOrder([
            (element("settings-account"), "ines"), (element("settings-devices"), "Devices"),
            (element("settings-security"), "Security"), (element("settings-notifications"), "Notifications"),
            (element("settings-privacy"), "Privacy"), (element("settings-parental"), "Parental control"),
            (element("settings-conversations"), "Conversations"), (element("settings-appearance"), "Appearance"),
            (element("settings-language"), "Language"), (element("settings-about"), "About and help"),
            (app.buttons["sign-out"], "Sign out"),
        ])
        openSettings("notifications")
        try await inOrder([
            (element("push"), "Push"),
            (app.buttons["hearing-one-to-one-all"], "All messages"),
            (app.buttons["hearing-one-to-one-mentions"], "Mentions and keywords"),
            (app.buttons["hearing-groups-all"], "All messages"),
            (app.switches["room-mentions"], "Messages to everyone (@room)"),
            (app.switches["invitations"], "Invitations"),
            (app.textFields["keyword-entry"], ""),
        ])
        openSettings("privacy")
        try await inOrder([
            (app.switches["read-receipts"], "Read receipts"),
            (app.switches["online-status"], "Online status"),
            (app.switches["previews"], "Link previews in encrypted rooms"),
            (app.switches["maps"], "Maps in encrypted rooms"),
            (element("ignored-people"), "Ignored people"),
        ])
        openSettings("conversations")
        try await inOrder([
            (app.segmentedControls["show-media"], ""),
            (app.switches["invite-pictures"], "Pictures in invitations"),
            (app.switches["send-smaller"], "Send pictures smaller"),
            (app.switches["show-unread-counts"], "Show unread counts"),
            (app.switches["effects"], "Effects"),
            (app.switches["adult-rooms"], "Show rooms marked as adult in the directory"),
        ])
        openSettings("appearance")
        try await inOrder([
            (app.segmentedControls["appearance"], ""),
            (app.segmentedControls["text-size"], ""),
            (app.buttons["font-interface"], "Typeface of the interface"),
            (app.buttons["font-chat"], "Typeface of conversations"),
        ])
        openSettings("language")
        try await inOrder([
            (app.buttons["language-device"], "As the device has it"),
            (app.buttons["language-nl"], "Nederlands"),
        ])
        openSettings("security")
        try await inOrder([(element("security"), "Verification and recovery"), (app.switches["app-lock"], "App lock")])
        openSettings("parental")
        try await inOrder([(element("parental-setup"), "")])
        openSettings("about")
        try await inOrder([
            (element("about-account"), "Account"),
            (element("about-licences"), "Open-source licences"),
            (app.switches["developer-mode"], "Developer mode"),
        ])
        shot("settings-end")
    }

    /// That each of `order`, on the page that is open, says its words and stands further down the
    /// page than the one before.
    private func inOrder(_ order: [(XCUIElement, String)]) async throws {
        // (What an element is known by is not asked of it: that would look for it on the page,
        // where one that scrolled away is no more.)
        let named = { (control: XCUIElement) in control.description }
        var before: XCUIElement?
        for (control, words) in order {
            // (Only ever further down the page: one that came above the last would not be
            // reached.)
            reach(control, "\(named(control)), after \(before.map(named) ?? "the top")")
            XCTAssertTrue(control.label.hasPrefix(words), "\(named(control)) says \(words): \(control.label)")
            // Where the one before is, if it is still on the page: above, or for chips of one
            // row, to the left. (Asked of one look at the page, once it has come to rest: a
            // row that has scrolled away is let go of by the list.)
            try await Task.sleep(for: .milliseconds(600))
            if let before, let was = try? before.snapshot(), let now = try? control.snapshot(),
               was.frame.minY >= app.windows.firstMatch.frame.minY {
                if abs(was.frame.minY - now.frame.minY) < 1 {
                    XCTAssertLessThan(was.frame.minX, now.frame.minX, "\(was.identifier) before \(now.identifier)")
                } else {
                    XCTAssertLessThan(was.frame.minY, now.frame.minY, "\(was.identifier) above \(now.identifier)")
                }
            }
            before = control
        }
    }
}

private extension Someone {
    /// Asks to join a room (a knock), with why.
    func askToJoin(_ roomId: String, saying reason: String) async throws {
        let room = roomId.addingPercentEncoding(withAllowedCharacters: .alphanumerics)!
        _ = try await lab.call("POST", "/_matrix/client/v3/knock/\(room)", ["reason": reason], token: token)
    }

    /// Whether the account's rule for conversations of two (the server's own, which the
    /// settings change) has every message notify.
    func hearsAllOfConversationsOfTwo() async throws -> Bool {
        let rules = try await lab.call("GET", "/_matrix/client/v3/pushrules/global/underride/.m.rule.room_one_to_one", token: token)
        let actions = rules["actions"] as? [Any] ?? []
        let enabled = try await lab.call("GET", "/_matrix/client/v3/pushrules/global/underride/.m.rule.room_one_to_one/enabled", token: token)
        return enabled["enabled"] as? Bool != false && actions.contains { $0 as? String == "notify" }
    }
}
