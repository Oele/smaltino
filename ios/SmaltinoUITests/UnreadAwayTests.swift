import XCTest

/// Unread counts and scroll position must survive backgrounding. The app pauses
/// (Background.swift); coming back, the sync brings each room of the list its newest event
/// only, and says that there was more.
final class UnreadAwayTests: FurnitureTest {
    /// Forty messages come into a room while the app is away, and twenty-five into the one
    /// she had open last (of which the sync asks for more than the newest event: twenty).
    /// Back, each room's row counts all that came, and in the conversation the button leads
    /// up to where she left it: the line stands under the last message she saw, with the
    /// first new one under it, and stays there.
    func testWhatCameWhileAwayIsCountedAndLedTo() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "ida\(run)"
        // Ida through the API as well: another device of hers, which is told where she left.
        let ida = try await lab.register(me, "ida-secret-1", signedIn: true)
        let ole = try await lab.register("ole\(run)", "ole-secret-1", signedIn: true)
        let room = "Night \(run)"
        let roomId = try await ole.createRoom(named: room, invite: [ida.userId])
        try await ole.send("good evening", to: roomId)
        let last = "Day \(run)"
        let lastId = try await ole.createRoom(named: last, invite: [ida.userId])
        try await ole.send("good day", to: lastId)

        // She reads the last message of the evening (said after she joined, which is a line
        // in the conversation too) and leaves the conversation: the server is told so. Then
        // she opens the other room, and goes back to the list.
        signIn(lab, me, "ida-secret-1")
        accept(room, saying: "good evening")
        let read = try await ole.send("read before the night", to: roomId)
        XCTAssertTrue(message("read before the night").waitForExistence(timeout: 30), "the last message of the evening")
        back()
        try await eventually("where she left, at the server") { await ida.leftAt(in: roomId) == read }
        accept(last, saying: "good day")
        back()

        try await putAway()
        let night = 40, day = 25
        for n in 1...night { try await ole.send("in the night \(n)", to: roomId) }
        for n in 1...day { try await ole.send("in the day \(n)", to: lastId) }
        app.activate()

        // (Both said, and gone on from where one fails: what follows is a finding of its own.)
        let row = app.buttons["room \(room)"], lastRow = app.buttons["room \(last)"]
        XCTAssertTrue(row.waitForExistence(timeout: 60), "the room in the list, after coming back")
        let counted = Date().addingTimeInterval(60)
        while !(row.label.contains("\(night) unread") && lastRow.label.contains("\(day) unread")) && Date() < counted {
            try await Task.sleep(for: .milliseconds(500))
        }
        shot("counted")
        continueAfterFailure = true
        XCTAssertTrue(row.label.contains("\(night) unread"), "all that came in the night, counted on the row; it says \"\(row.label)\"")
        XCTAssertTrue(lastRow.label.contains("\(day) unread"), "all that came into the room open last, counted; it says \"\(lastRow.label)\"")
        continueAfterFailure = false

        tap(row, until: message("in the night \(night)"), "the conversation, at its latest")
        let jump = app.buttons["jump-unread"]
        XCTAssertTrue(jump.waitForExistence(timeout: 30), "the way to what is new")
        shot("jump")
        jump.tap()
        let line = element("new-line")
        try await eventually("where she left, in sight") { inSight(message("read before the night")) }
        try await eventually("the line above what is new") { inSight(line) }
        XCTAssertTrue(inSight(message("in the night 1")), "the first new message under it")
        XCTAssertLessThan(message("read before the night").frame.midY, line.frame.midY, "the line stands under what she saw last")
        XCTAssertLessThan(line.frame.midY, message("in the night 1").frame.midY, "and over what is new")
        shot("led-to")
        // And it stays there: nothing takes her back to the latest a moment later.
        try await Task.sleep(for: .seconds(4))
        shot("led-to-later")
        XCTAssertTrue(inSight(message("read before the night")), "still where she left, a moment later")
        XCTAssertTrue(inSight(line), "the line still in sight, a moment later")
        XCTAssertFalse(inSight(message("in the night \(night)")), "not at the latest")
    }

    /// The conversation stays open while the app is away, as it does when the device is put
    /// away with it on screen: putting the app away is leaving the conversation as far as
    /// reading goes. Back, the button leads up to where she stopped reading before the
    /// night, not to where she had left the conversation the time before.
    func testComingBackToAConversationLeftOpenLeadsToWhereItWasLeft() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "uma\(run)"
        let uma = try await lab.register(me, "uma-secret-1", signedIn: true)
        let bas = try await lab.register("bas\(run)", "bas-secret-1", signedIn: true)
        let room = "Open \(run)"
        let roomId = try await bas.createRoom(named: room, invite: [uma.userId])
        try await bas.send("good evening", to: roomId)

        // She joins and leaves; much is said; she opens the conversation again, with the line
        // above what came, and reads all of it; then the device is put away with it open.
        signIn(lab, me, "uma-secret-1")
        accept(room, saying: "good evening")
        back()
        let row = app.buttons["room \(room)"]
        XCTAssertTrue(row.waitForExistence(timeout: 30), "the room in the list")
        let before = try await uma.leftAt(in: roomId)
        let evening = 30
        for n in 1...evening { try await bas.send("in the evening \(n)", to: roomId) }
        wait(until: row, says: "unread", "what came, counted")
        tap(row, until: message("in the evening \(evening)"), "the conversation, again")
        XCTAssertTrue(element("jump-unread").waitForExistence(timeout: 30), "the way to the line above what came")
        let read = try await bas.send("read before the night", to: roomId)
        XCTAssertTrue(message("read before the night").waitForExistence(timeout: 30), "the last message of the evening")
        try await putAway()
        try await eventually("where she stopped reading, at the server") { await uma.leftAt(in: roomId) == read }
        XCTAssertNotEqual(before, read)

        // More than the conversation loads of itself, coming back.
        let night = 80
        for n in 1...night { try await bas.send("in the night \(n)", to: roomId) }
        app.activate()
        XCTAssertTrue(message("in the night \(night)").waitForExistence(timeout: 60), "what came in the night, in the conversation")
        try await Task.sleep(for: .seconds(3))
        shot("open-back")

        let jump = app.buttons["jump-unread"]
        XCTAssertTrue(jump.waitForExistence(timeout: 30), "the way to what is new")
        jump.tap()
        try await Task.sleep(for: .seconds(5))
        shot("open-tapped")
        let line = element("new-line")
        try await eventually("where she stopped reading, in sight") { inSight(message("read before the night")) }
        try await eventually("the line above what is new") { inSight(line) }
        XCTAssertTrue(inSight(message("in the night 1")), "the first new message under it")
        XCTAssertLessThan(message("read before the night").frame.midY, line.frame.midY, "the line stands under what she read last")
        XCTAssertLessThan(line.frame.midY, message("in the night 1").frame.midY, "and over what is new")
        try await Task.sleep(for: .seconds(4))
        shot("open-led-to")
        XCTAssertTrue(inSight(message("read before the night")), "still where she stopped, a moment later")
    }

    /// That she left is told once the server has it, and on a slow connection that is after she
    /// is back: by then she has seen the line above what is new, and it has gone up out of sight
    /// under what came since. No button offers it as new once more then; what comes while she is
    /// away the next time is offered. The lab proxy keeps from the server where she left. (As on
    /// Android and the web: on the web it was offered, until 26 December 2026.)
    func testWhatWasSeenAfterComingBackIsNotOfferedOnceTheServerHasHeard() async throws {
        guard let proxy = labProxy() else { throw XCTSkip("no lab proxy: run the tests through scripts/ios.sh test") }
        let lab = try Lab()
        let run = Lab.run
        let me = "umb\(run)"
        let umb = try await lab.register(me, "umb-secret-1", signedIn: true)
        let bos = try await lab.register("bos\(run)", "bos-secret-1", signedIn: true)
        let room = "Slow \(run)"
        let roomId = try await bos.createRoom(named: room, invite: [umb.userId])
        try await bos.send("the glaze is mixed", to: roomId)

        // Up to where she has read waits at the proxy, this device's alone.
        signIn(Lab(through: proxy), me, "umb-secret-1")
        expandSection("Invites")
        XCTAssertTrue(app.buttons["accept \(room)"].waitForExistence(timeout: 60), "the invitation")
        let held = try await HeldSends.start(proxy, signedInAs: me, "POST", path: "/receipt/m[.]fully_read/")
        addTeardownBlock { try? await held.release() }
        accept(room, saying: "the glaze is mixed")
        // (Come in before her eyes: nothing here is new to her as she leaves.)
        try await bos.send("before the break", to: roomId)
        XCTAssertTrue(message("before the break").waitForExistence(timeout: 30), "what came before her eyes")
        try await eventually("that she saw it, on its way") { try await held.holding() }
        // (That she left there is the same place: it may go in a request of its own, or wait for
        // the one that is under way.)
        try await putAway()
        for n in 1...3 { try await bos.send("during \(n) of three", to: roomId) }
        app.activate()

        // Back, she sees the line with the three under it; then forty more come before her eyes,
        // and the line goes up out of sight. No button leads to it.
        let line = element("new-line"), jump = app.buttons["jump-unread"]
        try await eventually("the line, in sight over the three") { inSight(line) && inSight(message("during 1 of three")) }
        XCTAssertLessThan(line.frame.midY, message("during 1 of three").frame.midY, "the line over what came meanwhile")
        var last = ""
        for n in 1...40 { last = try await bos.send("after \(n) of forty", to: roomId) }
        try await eventually("the last of the forty, in sight") { inSight(message("after 40 of forty")) }
        try await eventually("the line, out of sight") { !inSight(line) }
        XCTAssertFalse(jump.exists, "nothing offered of what she saw")
        let waiting = try await held.holding()
        XCTAssertTrue(waiting, "where she left, still on its way")

        // Nor once the server has it: that, and up to where she has read since, right after it.
        try await held.release()
        try await eventually("where she left, at the server") { await umb.leftAt(in: roomId) != nil }
        try await Task.sleep(for: .seconds(3))
        shot("seen-not-offered")
        XCTAssertFalse(jump.exists, "nothing offered of what she saw, once the server knows where she left")

        // Left again: what comes meanwhile is new, and offered.
        try await putAway()
        try await eventually("where she left the second time, at the server") { await umb.leftAt(in: roomId) == last }
        for n in 1...40 { try await bos.send("later \(n) of forty", to: roomId) }
        app.activate()
        XCTAssertTrue(message("later 40 of forty").waitForExistence(timeout: 60), "what came the second time")
        XCTAssertTrue(jump.waitForExistence(timeout: 30), "the way to what is new")
        jump.tap()
        try await eventually("the line and what came under it, in sight") { inSight(line) && inSight(message("later 1 of forty")) }
        XCTAssertTrue(jump.waitForNonExistence(timeout: 10), "the way up, gone")
    }

    /// Of what came after where she left, much was not drawn as a message (reactions), so
    /// that the part of the room opened there holds little under it, and reaches the latest
    /// with its first look further down. She stays where the button led her: the room as it
    /// goes on takes over only once she is at the latest herself.
    func testWhereSheLeftStaysInSightWhenWhatFollowsIsShort() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "eva\(run)"
        let eva = try await lab.register(me, "eva-secret-1", signedIn: true)
        let tom = try await lab.register("tom\(run)", "tom-secret-1", signedIn: true)
        let room = "Short \(run)"
        let roomId = try await tom.createRoom(named: room, invite: [eva.userId])
        try await tom.send("good evening", to: roomId)

        signIn(lab, me, "eva-secret-1")
        accept(room, saying: "good evening")
        let read = try await tom.send("read before the night", to: roomId)
        XCTAssertTrue(message("read before the night").waitForExistence(timeout: 30), "the last message of the evening")
        back()
        try await eventually("where she left, at the server") { await eva.leftAt(in: roomId) == read }

        // Twelve reactions to it, then twenty-eight messages: more than the conversation
        // loads at first, and the part around where she left holds three of them.
        try await putAway()
        for n in 1...12 {
            try await tom.sendEvent("m.reaction", ["m.relates_to": ["rel_type": "m.annotation", "event_id": read, "key": "\(n)"]], to: roomId)
        }
        let night = 28
        for n in 1...night { try await tom.send("in the night \(n)", to: roomId) }
        app.activate()

        let row = app.buttons["room \(room)"]
        XCTAssertTrue(row.waitForExistence(timeout: 60), "the room in the list, after coming back")
        tap(row, until: message("in the night \(night)"), "the conversation, at its latest")
        let jump = app.buttons["jump-unread"]
        XCTAssertTrue(jump.waitForExistence(timeout: 30), "the way to what is new")
        jump.tap()
        let line = element("new-line")
        try await eventually("where she left, in sight") { inSight(message("read before the night")) }
        try await eventually("the line above what is new") { inSight(line) }
        shot("short-led-to")
        try await Task.sleep(for: .seconds(4))
        shot("short-led-to-later")
        XCTAssertTrue(inSight(message("read before the night")), "still where she left, a moment later")
        XCTAssertTrue(inSight(line), "the line still in sight, a moment later")
        XCTAssertFalse(inSight(message("in the night \(night)")), "not at the latest")
    }

    /// What she writes herself is never new to her: two pictures, the first with a caption,
    /// and a message right after them, sent with the conversation open, come under no line,
    /// and no button leads up to them; the server has her read up to the last of them, and
    /// the list counts nothing.
    func testNoButtonLeadsToOnesOwnMessages() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "ria\(run)"
        let ria = try await lab.register(me, "ria-secret-1", signedIn: true)
        let ben = try await lab.register("ben\(run)", "ben-secret-1", signedIn: true)
        let room = "Wall \(run)"
        let roomId = try await ben.createRoom(named: room, invite: [ria.userId])
        try await ben.send("good morning", to: roomId)

        // She reads what he says once she has joined (her joining is a line in the
        // conversation too), and goes back to the list: she left the conversation there.
        signIn(lab, me, "ria-secret-1")
        accept(room, saying: "good morning")
        let asked = try await ben.send("send the pictures", to: roomId)
        XCTAssertTrue(message("send the pictures").waitForExistence(timeout: 30), "his message")
        back()
        try await eventually("where she left, at the server") { await ria.leftAt(in: roomId) == asked }

        // Back in it: two pictures from the library, the first with a caption, and a message
        // right after them.
        let row = app.buttons["room \(room)"]
        XCTAssertTrue(row.waitForExistence(timeout: 30), "the room in the list")
        tap(row, until: message("send the pictures"), "the conversation, again")
        tap(element("attach"), until: element("attach-pictures"), "what can be attached")
        element("attach-pictures").tap()
        let photos = app.images.matching(identifier: "PXGGridLayout-Info")
        XCTAssertTrue(photos.firstMatch.waitForExistence(timeout: 30), "the photos of the library")
        photos.element(boundBy: 0).tap()
        photos.element(boundBy: 1).tap()
        // (iOS's picker's own button, which says "Add" or "Done".)
        let done = app.buttons.matching(NSPredicate(format: "label == 'Add' OR label == 'Done'")).firstMatch
        XCTAssertTrue(done.waitForExistence(timeout: 10), "the picker's button to add what was chosen")
        shot("own-chosen")
        done.tap()
        XCTAssertTrue(element("picked").waitForExistence(timeout: 30), "the pictures, ready to go")
        shot("own-picked")
        let composer = element("composer")
        composer.tap()
        composer.typeText("the wall, before")
        app.buttons["send"].tap()
        say("and after")
        var last: String?
        try await eventually("all three at the server", seconds: 60) {
            let events = try await ria.events(in: roomId).filter { $0["type"] as? String == "m.room.message" }
            let pictures = events.filter { content($0)["msgtype"] as? String == "m.image" }
            guard pictures.count == 2, events.contains(where: { content($0)["body"] as? String == "and after" }) else { return false }
            // (The latest of them, in the server's order, which need not be the order of sending.)
            last = events[0]["event_id"] as? String
            return true
        }
        try await eventually("read up to the last of them, at the server") { await ria.leftAt(in: roomId) == last }
        // (A moment for whatever would come of it.)
        try await Task.sleep(for: .seconds(3))
        shot("own-sent")
        XCTAssertFalse(app.buttons["jump-unread"].exists, "no way up to her own messages")
        XCTAssertFalse(element("new-line").exists, "no line over them")

        // In the list: nothing unread. Opened again: still no line, and no way up.
        back()
        XCTAssertTrue(row.waitForExistence(timeout: 30), "the room in the list, again")
        try await Task.sleep(for: .seconds(2))
        XCTAssertFalse(row.label.contains("unread"), "nothing unread in the list; it says \"\(row.label)\"")
        tap(row, until: message("and after"), "the conversation, opened again")
        try await Task.sleep(for: .seconds(3))
        XCTAssertFalse(app.buttons["jump-unread"].exists, "no way up, opened again")
        XCTAssertFalse(element("new-line").exists, "no line, opened again")

        // What he says while she looks at the end she sees come in: no line comes over it.
        try await ben.send("lovely", to: roomId)
        XCTAssertTrue(message("lovely").waitForExistence(timeout: 30), "his answer")
        try await Task.sleep(for: .seconds(3))
        shot("seen-come-in")
        XCTAssertFalse(element("new-line").exists, "no line over what she saw come in")
    }

    /// Waits until `element` says `text`, as a row of the list does with what is unread.
    private func wait(until element: XCUIElement, says text: String, _ what: String, seconds: Double = 30) {
        let until = Date().addingTimeInterval(seconds)
        while Date() < until {
            if element.exists && element.label.contains(text) { return }
            Thread.sleep(forTimeInterval: 0.5)
        }
        XCTFail("not within \(Int(seconds)) s: \(what); it says \"\(element.exists ? element.label : "nothing")\"")
    }

    /// Sends the app off the screen, and gives it the moment its pause takes.
    private func putAway() async throws {
        XCUIDevice.shared.press(.home)
        let away = app.wait(for: .runningBackground, timeout: 30) || app.state == .runningBackgroundSuspended
        XCTAssertTrue(away, "the app, off the screen")
        try await Task.sleep(for: .seconds(3))
    }
}

private func content(_ event: [String: Any]) -> [String: Any] { event["content"] as? [String: Any] ?? [:] }
