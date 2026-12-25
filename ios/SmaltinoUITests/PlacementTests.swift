import XCTest

/// Where the controls stand, relative to each other, as on Android (ui/Room.kt,
/// ui/ComposerRow.kt, ui/Rooms.kt): the row under a conversation (the box with the plus and
/// the emoji inside it, and the microphone or send beside it), the bar over it, and the room
/// list's bar and rows. The measures are Android's in points: each button 48 square; the box
/// 12 from the screen's edge, the filled button 4 beside it and 8 from the other edge; the
/// box's words 12 over and under them. Kept as pictures to set beside Android's, and the
/// frames in `placement.tsv` beside them.
final class PlacementTests: RoomTest {
    /// Writes where `element` is into `placement.tsv` with the pictures (scripts/ios.sh
    /// fetches both), to compare with Android's measures.
    private func note(_ screen: String, _ what: String, _ element: XCUIElement) {
        let f = element.exists ? element.frame : .zero
        let line = element.exists ? String(format: "%@\t%@\t%.1f\t%.1f\t%.1f\t%.1f\n", screen, what, f.minX, f.minY, f.width, f.height)
            : "\(screen)\t\(what)\tnot there\n"
        guard let folder = ProcessInfo.processInfo.environment["SMALTINO_SHOTS"], !folder.isEmpty else { return }
        let url = URL(fileURLWithPath: folder, isDirectory: true).appendingPathComponent("placement.tsv")
        try? FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        if let handle = try? FileHandle(forWritingTo: url) {
            handle.seekToEndOfFile()
            handle.write(Data(line.utf8))
            try? handle.close()
        } else {
            try? Data(line.utf8).write(to: url)
        }
    }

    private func noteComposer(_ screen: String) {
        for id in ["attach", "composer-box", "composer", "emoji-button", "record", "send", "drafting", "draft-cancel", "recording", "record-cancel",
                   "record-stop"] {
            note(screen, id, element(id))
        }
    }

    /// The row under the conversation as on Android (ComposerRow.kt), with `last` (the
    /// microphone, send or save) at its end: one box from 12 points in to 4 before `last`, the
    /// plus at its start and the emoji at its end inside it, the words between them; `last`
    /// beside it, 8 from the screen's edge (its circle 12). Each button 48 points square, all
    /// at the box's foot, which is 12 under its words: level with one line, beside the last
    /// of more. The words' view reaches down to the box's foot, at least 48 high: it takes a
    /// touch over the box between the plus and the emoji (its words 12 inside it).
    private func rowAsOnAndroid(_ last: String, _ when: String) {
        let window = app.windows.firstMatch.frame
        let (plus, box, words, emoji, end) = (element("attach").frame, element("composer-box").frame, element("composer").frame,
                                              element("emoji-button").frame, element(last).frame)
        let said = "\(when): plus \(plus), box \(box), words \(words), emoji \(emoji), \(last) \(end)"
        for (name, frame) in [("plus", plus), ("emoji", emoji), (last, end)] {
            XCTAssertEqual(frame.width, 48, accuracy: 0.5, "\(said): the \(name) 48 points wide")
            XCTAssertEqual(frame.height, 48, accuracy: 0.5, "\(said): and high")
            XCTAssertEqual(frame.maxY, box.maxY, accuracy: 1, "\(said): the \(name) at the box's foot")
        }
        XCTAssertEqual(box.minX, 12, accuracy: 1, "\(said): the box 12 from the edge")
        XCTAssertEqual(plus.minX, box.minX, accuracy: 1, "\(said): the plus at the box's start, inside it")
        XCTAssertEqual(words.minX, plus.maxX, accuracy: 1, "\(said): the words beside the plus")
        XCTAssertEqual(emoji.minX, words.maxX, accuracy: 1, "\(said): the emoji beside the words")
        XCTAssertEqual(emoji.maxX, box.maxX, accuracy: 1, "\(said): at the box's end, inside it")
        XCTAssertEqual(end.minX - box.maxX, 4, accuracy: 1, "\(said): the \(last) 4 beside the box, outside it")
        XCTAssertEqual(window.maxX - end.maxX, 8, accuracy: 1, "\(said): and 8 from the edge")
        XCTAssertGreaterThanOrEqual(box.height, 48 - 0.5, "\(said): the box at least 48 high")
        XCTAssertEqual(words.maxY, box.maxY, accuracy: 1, "\(said): the words' view down to the box's foot")
        XCTAssertGreaterThanOrEqual(words.height, 48 - 0.5, "\(said): and at least 48 high")
    }

    /// The people and the conversation: Bo's run, Ada's own, Bo's last word in "Tea"; Bo's
    /// mention of Ada in "Clay". Ada is the user.
    private func rooms(_ lab: Lab, _ run: String) async throws -> (me: String, tea: String, clay: String) {
        let me = "ada\(run)"
        let ada = try await lab.register(me, "ada-secret-1", signedIn: true)
        let bo = try await lab.register("bo\(run)", "bo-secret-1", signedIn: true)
        let tea = "Tea \(run)"
        let clay = "Clay \(run)"
        // (Where Ada may be in a call: elsewhere the bar has no button for it.)
        let teaId = try await bo.createRoom(named: tea, invite: [ada.userId], anyoneCalls: true)
        let clayId = try await bo.createRoom(named: clay, invite: [ada.userId])
        try await ada.join(teaId)
        try await ada.join(clayId)
        try await bo.send("Hello from Bo, the kiln is at 800 degrees", to: teaId)
        try await bo.send("a second one in the same run", to: teaId)
        try await ada.send("Hi Bo, from Ada", to: teaId)
        try await bo.send("the last word", to: teaId)
        try await bo.send("\(me): yours?", html: "<a href=\"https://matrix.to/#/\(ada.userId)\">\(me)</a>: yours?",
                          mentioning: [ada.userId], to: clayId)
        return (me, tea, clay)
    }

    /// The room list's bar as Android's: the account (its picture and name) at the start, the
    /// search at the end, and the "+" that starts something in the lower corner; the rows the
    /// screen's width, the time and what is unread at their end. Then the conversation's bar:
    /// the way back, the room's picture and name from the start, then the call, the reading
    /// view, the search and the info, close together. Then the row under it: empty, written
    /// in, four lines high, recording, and answering.
    func testTheControlsStandWhereAndroidHasThem() async throws {
        let lab = try Lab()
        let (me, tea, clay) = try await rooms(lab, Lab.run)
        app.launchArguments += ["--no-microphone"]
        signIn(lab, me, "ada-secret-1")
        let window = app.windows.firstMatch.frame
        let teaRow = app.buttons["room \(tea)"]
        let clayRow = app.buttons["room \(clay)"]
        try await eventually("both rows, counted") { teaRow.exists && clayRow.exists && clayRow.label.contains("1 unread") }
        // (iOS's offer to keep the password, which can come a while after the sign-in.)
        notNowToSavingThePassword(seconds: 20)
        shot("place-rooms")
        for id in ["account", "search-open", "start"] { note("rooms", id, element(id)) }
        note("rooms", "tea-row", teaRow)
        note("rooms", "clay-row", clayRow)
        let account = element("account").frame
        let search = element("search-open").frame
        let start = element("start").frame
        XCTAssertLessThan(account.minX, 30, "the account at the bar's start: \(account)")
        XCTAssertGreaterThan(account.width, 60, "its picture and its name: \(account)")
        XCTAssertGreaterThan(search.maxX, window.maxX - 30, "the search at its end: \(search)")
        XCTAssertEqual(account.midY, search.midY, accuracy: 2, "in one bar: \(account) \(search)")
        XCTAssertGreaterThan(start.minX, window.width * 0.75, "the \"+\" on the right: \(start)")
        XCTAssertGreaterThan(start.minY, window.height * 0.8, "in the lower corner: \(start)")
        XCTAssertEqual(teaRow.frame.width, window.width, accuracy: 1, "a row the screen's width: \(teaRow.frame)")
        // The accessibility frame can measure a 72-point row a few floating-point steps short.
        XCTAssertGreaterThanOrEqual(teaRow.frame.height, 72 - 1e-9, "as high as Android's: \(teaRow.frame)")
        XCTAssertLessThan(teaRow.frame.height, 80, "and no higher: \(teaRow.frame)")

        tap(teaRow, until: message("the last word"), "the conversation")
        let title = element("room-title")
        try await eventually("how many are in it, under its name") { title.label.contains("2 people") }
        shot("place-conversation")
        for id in ["room-title", "call-start", "room-search"] { note("conversation", id, element(id)) }
        let back = app.navigationBars.buttons.element(boundBy: 0).frame
        note("conversation", "back", app.navigationBars.buttons.element(boundBy: 0))
        let bar = ["call-start", "room-search"].map { element($0).frame }
        XCTAssertLessThan(title.frame.minX - back.maxX, 20, "the title right after the way back: \(back) \(title.frame)")
        XCTAssertGreaterThan(title.frame.width, 80, "the room's picture and its name: \(title.frame)")
        XCTAssertLessThan(title.frame.maxX, bar[0].minX, "before the buttons: \(title.frame) \(bar[0])")
        for (one, next) in zip(bar, bar.dropFirst()) {
            XCTAssertEqual(next.minX, one.maxX, accuracy: 1, "close together, in Android's order: \(bar)")
        }
        for one in bar {
            XCTAssertEqual(one.width, 44, accuracy: 0.5, "44 points each: \(bar)")
            XCTAssertEqual(one.midY, title.frame.midY, accuracy: 3, "in one line with the title: \(bar) \(title.frame)")
        }
        // (The room's info is behind its name: no "i" of its own.)
        XCTAssertGreaterThan(bar[1].maxX, window.maxX - 30, "the search last, at the end: \(bar)")

        noteComposer("conversation")
        rowAsOnAndroid("record", "empty")
        XCTAssertFalse(app.buttons["send"].exists, "the microphone, not send, with nothing written")

        let composer = element("composer")
        composer.tap()
        composer.typeText("Hello")
        XCTAssertTrue(app.buttons["send"].waitForExistence(timeout: 10), "send, once something is written")
        XCTAssertFalse(app.buttons["record"].exists, "in the microphone's place")
        shot("place-typed")
        noteComposer("typed")
        rowAsOnAndroid("send", "written in")

        composer.typeText("\ntwo\nthree\nfour")
        try await eventually("the box four lines high") { composer.frame.height > 60 }
        // (Taller only: the buttons where they were, beside the last line.)
        try await Task.sleep(for: .seconds(1))
        shot("place-lines")
        noteComposer("lines")
        rowAsOnAndroid("send", "four lines")

        // Empty again, the keyboard away: the microphone, and recording, where the time takes
        // the box's place and the cross and stop the emoji's and the microphone's.
        for _ in 0..<("Hello\ntwo\nthree\nfour".count) { composer.typeText(XCUIKeyboardKey.delete.rawValue) }
        XCTAssertTrue(app.buttons["record"].waitForExistence(timeout: 10), "the microphone again")
        app.windows.firstMatch.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.3)).tap()
        try await Task.sleep(for: .seconds(1))
        app.buttons["record"].tap()
        let allow = XCUIApplication(bundleIdentifier: "com.apple.springboard").buttons["Allow"].firstMatch
        if allow.waitForExistence(timeout: 8) { allow.tap() }
        XCTAssertTrue(element("recording").waitForExistence(timeout: 20), "recording")
        shot("place-recording")
        noteComposer("recording")
        let (said, cancel, stop) = (element("recording").frame, element("record-cancel").frame, element("record-stop").frame)
        let recording = "time \(said), cross \(cancel), stop \(stop)"
        XCTAssertEqual(said.minX, 16, accuracy: 1, "\(recording): the time 16 from the edge")
        XCTAssertEqual(window.maxX - stop.maxX, 16, accuracy: 1, "\(recording): stop 16 from the other")
        XCTAssertEqual(stop.minX - cancel.maxX, 8, accuracy: 1, "\(recording): the cross 8 beside it")
        XCTAssertEqual(cancel.width, 48, accuracy: 0.5, "\(recording): 48 points each")
        XCTAssertEqual(stop.width, 48, accuracy: 0.5, "\(recording): 48 points each")
        XCTAssertEqual(said.midY, stop.midY, accuracy: 1.5, "\(recording): in one line")
        app.buttons["record-cancel"].tap()
        XCTAssertTrue(app.buttons["record"].waitForExistence(timeout: 10), "the box again")

        // Answering: the card of what is answered at the top of the box, 8 inside it, its
        // cross 44 points to touch; the buttons still at the box's foot.
        press(message("the last word"), until: element("action-reply"), "what can be done with the message")
        shot("place-actions")
        element("action-reply").tap()
        let drafting = element("drafting")
        XCTAssertTrue(drafting.waitForExistence(timeout: 10), "the card of what is answered")
        composer.typeText("and an answer")
        try await Task.sleep(for: .seconds(1))
        shot("place-reply")
        noteComposer("reply")
        rowAsOnAndroid("send", "answering")
        let cross = element("draft-cancel").frame
        let box = element("composer-box").frame
        XCTAssertLessThan(drafting.frame.maxY, composer.frame.minY, "the card over the words: \(drafting.frame) \(composer.frame)")
        XCTAssertEqual(drafting.frame.minX, box.minX + 8 + 16, accuracy: 1, "8 inside the box, its words 16 in: \(drafting.frame) \(box)")
        XCTAssertEqual(cross.maxX, box.maxX - 8, accuracy: 1, "the cross 8 inside its end: \(cross) \(box)")
        XCTAssertEqual(cross.minY, box.minY + 8 + 8, accuracy: 1, "the card 8 under the box's top: \(cross) \(box)")
        XCTAssertGreaterThanOrEqual(cross.width, 44, "the cross 44 points to touch: \(cross)")
        XCTAssertGreaterThanOrEqual(cross.height, 44, "the cross 44 points to touch: \(cross)")
    }
}
