import XCTest

/// Whether a room is encrypted, as a browser's address bar says whether a page's connection is
/// secure: a lock before the room's name, on its line, not among the
/// buttons at the bar's end; a button named by what it says, whose popover says what that
/// means (RoomLock.swift). Encrypted: who can read it, who is verified, and the way to the
/// people. Not encrypted: an open lock, the server can read it, and the way to the settings
/// where it can be switched on, for whoever may. "Not encrypted" stands under the name, as
/// "Not secure", in a conversation of two and in a private room; in a public room only the
/// open lock. Pictures of each in light, dark and black (`lock-…`). As Android's RoomLockTest
/// and the web's.
final class RoomLockTests: RoomTest {
    func testTheLockBeforeARoomsNameSaysWhetherItIsEncrypted() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "ida\(run)"
        let ida = try await lab.register(me, "ida-secret-1", signedIn: true)
        let jon = try await lab.register("jon\(run)", "jon-secret-1", signedIn: true)
        // Her encrypted room with Jon in it; a conversation of the two that is not encrypted
        // (made elsewhere: smaltino's own are); and her public room.
        let kiln = "Kiln club \(run)"
        let talk = "Ida and Jon \(run)"
        let studio = "Open studio \(run)"
        try await jon.join(try await ida.createSealedRoom(named: kiln, invite: [jon.userId]))
        let direct = try await lab.call("POST", "/_matrix/client/v3/createRoom", [
            "name": talk, "preset": "trusted_private_chat", "is_direct": true, "invite": [jon.userId],
        ], token: ida.token)["room_id"] as! String
        try await jon.join(direct)
        try await ida.keepDirect(direct, with: jon.userId)
        _ = try await ida.createPublicRoom(named: studio, alias: "studio\(run)")
        // Jon on a device of his own: his keys are there to be verified, or not.
        let jons = try await Peer.signIn(lab, "jon\(run)", "jon-secret-1")
        signIn(lab, me, "ida-secret-1")

        let lock = app.buttons["room-lock"]
        let title = app.buttons["room-title"]
        /// Opens the room called `name` from the list.
        func open(_ name: String) {
            let row = app.buttons["room \(name)"]
            XCTAssertTrue(row.waitForExistence(timeout: 60), "\(name) in the list")
            tap(row, until: title, "the conversation of \(name)")
            XCTAssertTrue(lock.waitForExistence(timeout: 30), "the lock in \(name)")
            settle()
        }

        // Encrypted: the lock before the name, past the room's picture (32, and 12 after it),
        // on the name's line; not among the buttons at the bar's end; no word under the name.
        open(kiln)
        XCTAssertEqual(lock.label, "Encrypted")
        XCTAssertLessThan(abs(lock.frame.midX - (title.frame.minX + 44 + 8)), 2, "the lock before the name: \(lock.frame), \(title.frame)")
        XCTAssertLessThan(lock.frame.midY, title.frame.midY, "the lock on the name's line, over the line under it")
        XCTAssertTrue(title.label.contains("2 people"), "the line under the name: \(title.label)")
        XCTAssertFalse(title.label.contains("Not encrypted"), "no word under the name: \(title.label)")
        XCTAssertFalse(element("room-encrypted").exists, "nothing of encryption among the bar's buttons")
        // It takes a touch over 44 points about it, as iOS asks, but not one on the name or
        // the line under it, which stays the title's (LockArea in RoomLock.swift), as on
        // Android and the web: left of it and over its drawing, its popover; on the name's
        // first letters, and under it on the line under the name, the room's info. (The
        // pictures, `lock-touch` and `lock-touch-largest`, are of where it was touched.)
        /// What a touch `by` points from the lock's middle opened: its popover or the room's
        /// info (closed again), or nothing.
        func touched(_ by: CGVector) -> String {
            let popover = element("lock-words")
            lock.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5)).withOffset(by).tap()
            let opened = app.descendants(matching: .any)
                .matching(NSPredicate(format: "identifier IN {'lock-words', 'people-row'}")).firstMatch
            guard opened.waitForExistence(timeout: 10) else { return "nothing" }
            if popover.exists {
                settle()
                app.windows.firstMatch.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.7)).tap()
                XCTAssertTrue(popover.waitForNonExistence(timeout: 10), "the lock's popover, closed")
                // (While it goes, a touch can pass the lock by, to the title under it.)
                settle()
                return "the lock's popover"
            }
            settle()
            back()
            XCTAssertTrue(lock.waitForExistence(timeout: 30), "the conversation again")
            still(lock)
            return "the room's info"
        }
        func touchesAboutTheLock(_ size: String, lineUnder: Bool = true) {
            settle()
            // (Over the lock: over its drawing, and in the bar over the title too, near the top
            // of the bar's row. The line under the name, 8 points over the title's foot: at the
            // usual size 17 under the lock's middle, within its 22. Where there is none, at an
            // accessibility size, not touched.)
            let underIt = title.frame.maxY - 8 - lock.frame.midY
            for (what, by, opens) in [
                ("20 points left of the lock", CGVector(dx: -20, dy: 0), "the lock's popover"),
                ("over the lock", CGVector(dx: 0, dy: -12), "the lock's popover"),
                ("on the name's first letters", CGVector(dx: 15, dy: 0), "the room's info"),
            ] + (lineUnder ? [("on the line under the name, under the lock", CGVector(dx: 0, dy: underIt), "the room's info")] : []) {
                XCTAssertEqual(touched(by), opens, "\(size): a touch \(what) (\(by.dx), \(by.dy) from \(lock.frame), in \(title.frame))")
            }
        }
        shot("lock-touch")
        touchesAboutTheLock("at the usual size")
        // Its popover: who can read it, and that Jon is not verified (yet).
        let verified = element("lock-verified")
        func panel() {
            touch(lock, until: element("lock-words"), "what the lock means")
            XCTAssertTrue(verified.waitForExistence(timeout: 30), "who is verified")
            settle()
        }
        panel()
        XCTAssertTrue(element("lock-words").label.contains("Only the people in this room can read its messages."), element("lock-words").label)
        XCTAssertTrue(verified.label.contains("1 person here is not verified."), verified.label)
        try await inEachLook(startingAgain: "lock-encrypted") {
            open(kiln)
            panel()
        }
        // It leads to the room's people, in its info; back from there, to the info.
        touch(element("lock-people"), until: element("people-search"), "the room's people")
        back()
        XCTAssertTrue(element("people-row").waitForExistence(timeout: 30), "the room's info")
        back()
        XCTAssertTrue(title.waitForExistence(timeout: 30), "the conversation again")
        back()

        // A conversation of two that is not encrypted: the open lock, and "Not encrypted"
        // under the name; the popover leads to the settings, where encryption is switched on,
        // not here.
        open(talk)
        XCTAssertEqual(lock.label, "Not encrypted")
        XCTAssertTrue(title.label.contains("Not encrypted"), "the word under the name: \(title.label)")
        try await inEachLook(startingAgain: "lock-direct") { open(talk) }
        touch(lock, until: element("lock-settings"), "the way to the settings")
        XCTAssertTrue(element("lock-words").label.contains("The server can read these messages."), element("lock-words").label)
        XCTAssertFalse(element("encrypt-room").exists, "not switched on from here")
        settle()
        try await inEachLook(startingAgain: "lock-direct-popover") {
            open(talk)
            touch(lock, until: element("lock-settings"), "the way to the settings")
            settle()
        }
        touch(element("lock-settings"), until: element("joining-invited"), "the room's settings")
        reach(element("encrypt-room"), "the way to switch encryption on, there")
        back()
        XCTAssertTrue(element("people-row").waitForExistence(timeout: 30), "the room's info")
        // Its info: not encrypted, in a mark under the name, and no more; under the name Jon's
        // Matrix ID, and a row to him first, as Element X's profile, which shows him.
        XCTAssertTrue(element("mark-not-encrypted").waitForExistence(timeout: 30), "the mark that it is not encrypted")
        XCTAssertEqual(element("mark-not-encrypted").label, "Not encrypted")
        XCTAssertFalse(element("mark-public").exists, "no mark of a public room")
        XCTAssertEqual(element("info-address").label, jon.userId, "Jon's Matrix ID under the name")
        let him = element("direct-person")
        XCTAssertTrue(him.label.contains("About jon\(run)"), him.label)
        touch(him, until: element("person-id"), "Jon, looked at closely")
        XCTAssertEqual(element("person-id").label, jon.userId)
        back()
        XCTAssertTrue(element("people-row").waitForExistence(timeout: 30), "the room's info again")
        back()
        XCTAssertTrue(title.waitForExistence(timeout: 30), "the conversation again")
        back()

        // A public room: the open lock, and no word under the name.
        open(studio)
        XCTAssertEqual(lock.label, "Not encrypted")
        XCTAssertTrue(title.label.contains("Only you"), "the line under the name: \(title.label)")
        XCTAssertFalse(title.label.contains("Not encrypted"), "no word under the name: \(title.label)")
        touch(lock, until: element("lock-words"), "what the lock means")
        XCTAssertTrue(element("lock-words").label.contains("The server can read these messages."), element("lock-words").label)
        settle()
        try await inEachLook(startingAgain: "lock-public") {
            open(studio)
            touch(lock, until: element("lock-words"), "what the lock means")
            settle()
        }
        // Its info says so in marks under its name, as Element X's: not encrypted, and open to
        // anyone; and under its name the address it goes by.
        app.windows.firstMatch.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.7)).tap()
        XCTAssertTrue(element("lock-words").waitForNonExistence(timeout: 10), "the lock's popover, closed")
        settle()
        touch(title, until: element("people-row"), "the room's info")
        XCTAssertTrue(element("info-address").waitForExistence(timeout: 30), "the address under the name")
        XCTAssertEqual(element("info-address").label, "#studio\(run):\(ida.server)")
        XCTAssertTrue(element("mark-not-encrypted").exists, "the mark that it is not encrypted")
        XCTAssertEqual(element("mark-public").label, "Public room")
        shot("room-info-public")
        back()
        XCTAssertTrue(title.waitForExistence(timeout: 30), "the conversation again")

        // At an accessibility size of text the bar is one row (RoomView.swift, the owner's
        // choice 2026-12-11): the name in it on one line, the lock before it, no line under it
        // and no band under the bar; the lock's touches by the same rule.
        app.terminate()
        app.launchArguments = ["--mute", "-UIPreferredContentSizeCategoryName", "UICTContentSizeCategoryAccessibilityL"]
        app.launch()
        XCTAssertTrue(app.navigationBars.firstMatch.waitForExistence(timeout: 60), "the app, again")
        // (It opens again the conversation that was open: back to the list from it.)
        if title.waitForExistence(timeout: 5) {
            back()
            _ = title.waitForNonExistence(timeout: 10)
        }
        open(kiln)
        XCTAssertFalse(element("title-band").exists, "no band under the bar")
        let bar = app.navigationBars.firstMatch.frame
        XCTAssertTrue(bar.contains(CGPoint(x: lock.frame.midX, y: lock.frame.midY)), "the lock in the bar: \(lock.frame), \(bar)")
        XCTAssertTrue(title.frame.minY >= bar.minY - 1 && title.frame.maxY <= bar.maxY + 1, "the name in the bar: \(title.frame), \(bar)")
        XCTAssertFalse(title.label.contains("2 people"), "no line under the name: \(title.label)")
        XCTAssertTrue(app.buttons["room-more"].exists, "\"More\" at the bar's end")
        shot("lock-touch-largest")
        touchesAboutTheLock("at an accessibility size", lineUnder: false)
        _ = jons
    }
}
