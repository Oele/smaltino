import UIKit
import XCTest

/// Where the screen is wide, the list and the open conversation stand side by side, as on
/// the web: on an iPad, in either orientation (run on an iPad's simulator:
/// `SMALTINO_IOS_DEVICE="iPad Pro 13-inch (M5)" scripts/ios.sh test`), and on a large
/// iPhone on its side, as iOS's own Messages has it there. An iPhone upright keeps its one
/// stack, the conversation over the list. As the web's two panes and Android's wide layout.
final class WideTests: RoomTest {
    /// Turns the device on its side, and upright again after the test, whatever came of it.
    /// (Not in an async `tearDown`: after a failure XCTest waits for that on the main thread,
    /// which it needs, and the run stood still.)
    private func onItsSide() {
        XCUIDevice.shared.orientation = .landscapeLeft
        addTeardownBlock { MainActor.assumeIsolated { XCUIDevice.shared.orientation = .portrait } }
    }

    /// Both columns from the start, what to do in the conversation's place; a room chosen
    /// opens beside the list, lit there; a link to another room changes what is beside it;
    /// the room's info comes in over the conversation, in its column; the list's search takes
    /// that column until it is closed; turned upright and back, the room stays open.
    func testTheListAndTheConversationStandSideBySide() async throws {
        try XCTSkipUnless(UIDevice.current.userInterfaceIdiom == .pad, "side by side in any orientation: an iPad's")
        onItsSide()
        let lab = try Lab()
        let run = Lab.run
        let me = try await lab.register("wen\(run)", "wen-secret-1", signedIn: true)
        let pip = try await lab.register("pip\(run)", "pip-secret-1", signedIn: true)
        let (kiln, glaze) = ("Kiln \(run)", "Glaze \(run)")
        let glazeId = try await pip.createRoom(named: glaze, invite: [me.userId])
        try await me.join(glazeId)
        try await pip.send("the glaze is mixed", to: glazeId)
        let kilnId = try await pip.createRoom(named: kiln, invite: [me.userId])
        try await me.join(kilnId)
        try await pip.send("the kiln is hot", to: kilnId)
        let toGlaze = "https://matrix.to/#/\(glazeId)"
        try await pip.send(toGlaze, to: kilnId)

        signIn(lab, "wen\(run)", "wen-secret-1")
        let kilnRow = app.buttons["room \(kiln)"]
        let glazeRow = app.buttons["room \(glaze)"]
        XCTAssertTrue(kilnRow.waitForExistence(timeout: 60), "the room in the list")
        XCTAssertTrue(glazeRow.waitForExistence(timeout: 30), "the other room in the list")

        // Beside the list, while no conversation is open: what to do.
        let pick = element("pick-conversation")
        XCTAssertTrue(pick.waitForExistence(timeout: 30), "what to do, beside the list")
        XCTAssertLessThanOrEqual(kilnRow.frame.maxX, pick.frame.minX, "the list at the start, what to do beside it")
        XCTAssertFalse(kilnRow.isSelected, "no room lit")
        // (iOS's offer to keep the password, which comes when it likes, answered first.)
        notNowToSavingThePassword(seconds: 5)
        shot("wide-nothing-open")

        // A room chosen: its conversation beside the list, which stays, the room lit in it.
        tap(kilnRow, until: message("the kiln is hot"), "the conversation beside the list")
        XCTAssertTrue(kilnRow.isHittable, "the list, still there")
        chosen(kilnRow, "the open room, lit in the list")
        XCTAssertFalse(glazeRow.isSelected, "the other room, not")
        XCTAssertLessThanOrEqual(kilnRow.frame.maxX, message("the kiln is hot").frame.minX, "side by side")
        XCTAssertFalse(pick.exists, "what to do, gone")
        // (No way back to the list, which is there: the bar has the room's buttons only.)
        XCTAssertTrue(app.buttons["room-title"].waitForExistence(timeout: 30), "the bar over the conversation")
        shot("wide-ipad-light")
        shot("wide-room")

        // Marked as unread from its row, beside its conversation: it stays so while what comes in
        // there is read, until its row is chosen again.
        let marking = app.buttons["room-unread"]
        for _ in 0..<4 where !marking.exists {
            kilnRow.press(forDuration: 1)
            _ = marking.waitForExistence(timeout: 8)
        }
        XCTAssertEqual(marking.label, "Mark as unread")
        marking.tap()
        try await eventually("marked unread, as the server has it") { try await me.markedUnread(kilnId) }
        try await pip.send("the kiln cools", to: kilnId)
        XCTAssertTrue(message("the kiln cools").waitForExistence(timeout: 30), "what came in, in the conversation")
        try await Task.sleep(for: .seconds(3))
        let still = try await me.markedUnread(kilnId)
        XCTAssertTrue(still, "the mark, still there")
        kilnRow.tap()
        try await eventually("read, as the server has it") { try await !me.markedUnread(kilnId) }

        // A link to the other room: that room beside the list instead, lit there.
        let link = message(toGlaze)
        XCTAssertTrue(link.waitForExistence(timeout: 30), "the message with the link")
        for height in [0.5, 0.3, 0.7] where !message("the glaze is mixed").exists {
            link.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: height)).tap()
            _ = message("the glaze is mixed").waitForExistence(timeout: 10)
        }
        XCTAssertTrue(message("the glaze is mixed").waitForExistence(timeout: 30), "the linked room, beside the list")
        XCTAssertTrue(message("the kiln is hot").waitForNonExistence(timeout: 10), "the first room, gone from beside it")
        chosen(glazeRow, "the linked room, lit in the list")
        XCTAssertFalse(kilnRow.isSelected, "the first room, no longer")
        XCTAssertTrue(glazeRow.isHittable, "the list, still there")
        shot("wide-linked")

        // The room's info over its conversation, in its column; the list stays. Another room
        // chosen there: that room's conversation, the info gone with the room it was of.
        touch(app.buttons["room-title"], until: element("copy-link"), "the room's info")
        XCTAssertTrue(glazeRow.isHittable, "the list, beside the info")
        XCTAssertLessThanOrEqual(glazeRow.frame.maxX, element("copy-link").frame.minX, "the info in the conversation's column")
        shot("wide-info")
        tap(kilnRow, until: message("the kiln is hot"), "the other room, from beside its info")
        XCTAssertTrue(element("copy-link").waitForNonExistence(timeout: 10), "the info, gone")
        chosen(kilnRow, "the room chosen, lit")

        // Upright: still side by side, the room still open and lit. And on its side again.
        XCUIDevice.shared.orientation = .portrait
        try await eventually("upright, the room still open") {
            self.message("the kiln is hot").exists && self.standsBefore(kilnRow, "the kiln is hot")
        }
        chosen(kilnRow, "the room, still lit upright")
        shot("wide-upright")
        XCUIDevice.shared.orientation = .landscapeLeft
        try await eventually("on its side again, the room still open") {
            self.message("the kiln is hot").exists && self.standsBefore(kilnRow, "the kiln is hot")
        }
        chosen(kilnRow, "the room, still lit on its side")

        // The list's search, in the conversation's column; closed, the room is back.
        touch(app.buttons["search-open"], until: element("search"), "the search")
        XCTAssertTrue(kilnRow.isHittable, "the list, beside the search")
        XCTAssertLessThanOrEqual(kilnRow.frame.maxX, element("search").frame.minX, "the search in the conversation's column")
        XCTAssertFalse(kilnRow.isSelected, "no room lit while the search is there")
        shot("wide-search")
        touch(app.buttons["search-close"], until: message("the kiln is hot"), "the room, back")
        chosen(kilnRow, "the room, lit again")

        // Dark, as it looks.
        appearance("Dark")
        XCTAssertTrue(message("the kiln is hot").waitForExistence(timeout: 30), "the room, still open")
        chosen(kilnRow, "the room, lit in the dark")
        shot("wide-ipad-dark")
    }

    /// An iPhone turned on its side and back: the open room stays open. Where the screen is
    /// then wide (the large iPhones), beside the list, lit there; else over the list, as
    /// upright. Upright again, over the list as before, which the way back leads to.
    func testAnIPhoneTurnedOnItsSideKeepsTheRoomOpen() async throws {
        try XCTSkipIf(UIDevice.current.userInterfaceIdiom == .pad, "an iPhone's")
        let lab = try Lab()
        let run = Lab.run
        let me = try await lab.register("tam\(run)", "tam-secret-1", signedIn: true)
        let pip = try await lab.register("pip\(run)", "pip-secret-1", signedIn: true)
        let wheel = "Wheel \(run)"
        let wheelId = try await pip.createRoom(named: wheel, invite: [me.userId])
        try await me.join(wheelId)
        try await pip.send("the wheel is free", to: wheelId)

        signIn(lab, "tam\(run)", "tam-secret-1")
        let row = app.buttons["room \(wheel)"]
        touch(row, until: message("the wheel is free"), "the conversation")
        try await eventually("upright: the conversation over the list") { !(row.exists && row.isHittable) }

        onItsSide()
        try await eventually("on its side, the room still open") { self.message("the wheel is free").exists }
        if row.waitForExistence(timeout: 5) && row.isHittable {
            // Wide: the list beside the conversation, the room lit in it.
            XCTAssertTrue(standsBefore(row, "the wheel is free"), "side by side")
            chosen(row, "the open room, lit in the list")
            shot("wide-iphone-on-its-side")
        } else {
            shot("iphone-on-its-side")
        }

        XCUIDevice.shared.orientation = .portrait
        try await eventually("upright again, the room open over the list") {
            self.message("the wheel is free").exists && !(row.exists && row.isHittable)
        }
        back()
        XCTAssertTrue(row.waitForExistence(timeout: 30), "the list, by the way back")
        XCTAssertTrue(message("the wheel is free").waitForNonExistence(timeout: 10), "the conversation, gone")
        XCTAssertFalse(row.isSelected, "no room lit in the list of the one stack")
    }

    /// The list beside the conversation is full, compact or hidden, as chosen from its "List
    /// view" menu (RoomsView.swift, `ListFold`): compact, a rail of the rooms' pictures with
    /// what waits in each, the open one lit, one touched opening its room; hidden, the
    /// conversation alone, with "Show the list" at the start of its bar, which brings back the
    /// rail it was before. The choice is kept on the device, past a new start of the app. As
    /// the web's and Android's.
    func testTheListFullCompactOrHidden() async throws {
        try XCTSkipUnless(UIDevice.current.userInterfaceIdiom == .pad, "side by side in any orientation: an iPad's")
        onItsSide()
        let lab = try Lab()
        let run = Lab.run
        let me = try await lab.register("ria\(run)", "ria-secret-1", signedIn: true)
        let pip = try await lab.register("pip\(run)", "pip-secret-1", signedIn: true)
        let (kiln, glaze) = ("Kiln \(run)", "Glaze \(run)")
        let glazeId = try await pip.createRoom(named: glaze, invite: [me.userId])
        try await me.join(glazeId)
        try await pip.send("the glaze is mixed", to: glazeId)
        let kilnId = try await pip.createRoom(named: kiln, invite: [me.userId])
        try await me.join(kilnId)
        try await pip.send("the kiln is hot", to: kilnId)

        signIn(lab, "ria\(run)", "ria-secret-1")
        let kilnRow = app.buttons["room \(kiln)"]
        let glazeRow = app.buttons["room \(glaze)"]
        XCTAssertTrue(kilnRow.waitForExistence(timeout: 60), "the room in the list")
        XCTAssertTrue(glazeRow.waitForExistence(timeout: 30), "the other room in the list")
        notNowToSavingThePassword(seconds: 5)
        tap(kilnRow, until: message("the kiln is hot"), "the conversation beside the list")
        chosen(kilnRow, "the open room, lit in the list")
        let view = element("list-view")
        XCTAssertTrue(view.waitForExistence(timeout: 30), "the list's view, in its bar")
        XCTAssertEqual(view.label, "List view")
        XCTAssertFalse(app.buttons["show-list"].exists, "no way to show a list that is there")
        shot("fold-full")

        // Compact: a rail of the rooms' pictures beside the conversation, the open one lit.
        let rail = element("list-rail")
        chooseFold("Compact list", until: rail)
        XCTAssertTrue(kilnRow.waitForNonExistence(timeout: 10), "the list's rows, gone")
        let kilnRail = app.buttons["rail \(kiln)"]
        let glazeRail = app.buttons["rail \(glaze)"]
        XCTAssertTrue(kilnRail.waitForExistence(timeout: 30), "the room, in the rail")
        XCTAssertTrue(glazeRail.waitForExistence(timeout: 30), "the other room, in the rail")
        chosen(kilnRail, "the open room, lit in the rail")
        XCTAssertFalse(glazeRail.isSelected, "the other room, not")
        XCTAssertTrue(kilnRail.label.hasPrefix(kiln), "the room's name, to VoiceOver: \(kilnRail.label)")
        XCTAssertLessThanOrEqual(rail.frame.width, 100, "a narrow rail: \(rail.frame.width)")
        XCTAssertLessThanOrEqual(kilnRail.frame.maxX, message("the kiln is hot").frame.minX, "the rail beside the conversation")
        XCTAssertTrue(app.buttons["account"].exists, "the account, at the rail's top")
        XCTAssertTrue(app.buttons["search-open"].exists, "the search, at the rail's top")
        XCTAssertTrue(view.exists, "the list's view, at the rail's top")
        // Something new in the other room: its picture says how much waits there.
        try await pip.send("the glaze ran", to: glazeId)
        try await eventually("what waits in the other room, on its picture") { glazeRail.label.contains("2 unread") }
        shot("fold-compact")

        // A picture touched opens its room, lit in its place.
        tap(glazeRail, until: message("the glaze ran"), "the other room, from the rail")
        chosen(glazeRail, "the room opened, lit in the rail")
        XCTAssertTrue(message("the kiln is hot").waitForNonExistence(timeout: 10), "the first room, gone from beside it")

        // Hidden: the conversation alone, with the way to show the list at the start of its bar.
        let show = app.buttons["show-list"]
        chooseFold("Hide the list", until: show)
        XCTAssertTrue(rail.waitForNonExistence(timeout: 10), "no rail")
        XCTAssertFalse(glazeRow.exists, "no list")
        XCTAssertEqual(show.label, "Show the list")
        XCTAssertTrue(message("the glaze ran").exists, "the conversation, still open")
        XCTAssertLessThan(message("the glaze ran").frame.minX, 200, "the conversation from the screen's start")
        shot("fold-hidden")

        // Kept past a new start of the app.
        app.terminate()
        app.launchArguments = app.launchArguments.filter { $0 != "--forget-everything" }
        app.launch()
        XCTAssertTrue(message("the glaze ran").waitForExistence(timeout: 60), "the room, open again")
        XCTAssertTrue(show.waitForExistence(timeout: 30), "the list, still hidden")
        XCTAssertFalse(rail.exists, "no rail")

        // Shown again: the rail, as it was before it was hidden.
        tap(show, until: rail, "the rail again")
        chosen(glazeRail, "the open room, lit in the rail again")
        XCTAssertTrue(show.waitForNonExistence(timeout: 10), "no way to show the list, which is there")

        // And full again, from the rail's top.
        chooseFold("Full list", until: glazeRow)
        XCTAssertTrue(rail.waitForNonExistence(timeout: 10), "no rail")
        chosen(glazeRow, "the open room, lit in the list")
    }

    /// While the list is compact or hidden, what it says over itself about the account (here:
    /// that recovery is not set up) stands over what is beside it instead, under its bar and
    /// above what it holds: what to do where no conversation is open, the search (from the
    /// rail), and the conversation; once, never over the list as well. Whole again, over the
    /// list alone. (Until 2026-12-22 it was said nowhere while the list was compact or hidden.)
    /// As the web's and Android's.
    func testTheListsNoticesStandBesideItWhileItIsCompactOrHidden() async throws {
        try XCTSkipUnless(UIDevice.current.userInterfaceIdiom == .pad, "side by side in any orientation: an iPad's")
        onItsSide()
        let lab = try Lab()
        let run = Lab.run
        let me = try await lab.register("una\(run)", "una-secret-1", signedIn: true)
        let vos = try await lab.register("vos\(run)", "vos-secret-1", signedIn: true)
        let slip = "Slip \(run)"
        let slipId = try await vos.createRoom(named: slip, invite: [me.userId])
        try await me.join(slipId)
        try await vos.send("the slip is sieved", to: slipId)

        signIn(lab, "una\(run)", "una-secret-1")
        let slipRow = app.buttons["room \(slip)"]
        XCTAssertTrue(slipRow.waitForExistence(timeout: 60), "the room in the list")
        notNowToSavingThePassword(seconds: 5)
        let advice = element("notice Set up recovery")
        let nothingOpen = element("pick-conversation")
        XCTAssertTrue(advice.waitForExistence(timeout: 60), "the advice over the list")
        XCTAssertTrue(nothingOpen.exists, "nothing open beside it")
        XCTAssertLessThan(advice.frame.maxX, nothingOpen.frame.minX, "the advice in the list's column")

        // Compact: over what to do, beside the rail.
        let rail = element("list-rail")
        chooseFold("Compact list", until: rail)
        besideTheList(advice, above: nothingOpen, beside: rail, "compact, nothing open")
        shot("fold-compact-notices")
        // The search, from the rail's top: over its field.
        tap(app.buttons["search-open"], until: element("search"), "the search beside the rail")
        besideTheList(advice, above: element("search"), beside: rail, "compact, the search")
        tap(app.buttons["search-close"], until: nothingOpen, "what to do again")
        // A conversation, from the rail: over its messages.
        let slipRail = app.buttons["rail \(slip)"]
        tap(slipRail, until: message("the slip is sieved"), "the conversation beside the rail")
        besideTheList(advice, above: message("the slip is sieved"), beside: rail, "compact, a conversation")

        // Hidden: over the conversation, from the screen's start; and over what to do.
        let show = app.buttons["show-list"]
        chooseFold("Hide the list", until: show)
        XCTAssertTrue(rail.waitForNonExistence(timeout: 10), "no rail")
        besideTheList(advice, above: message("the slip is sieved"), beside: nil, "hidden, a conversation")
        shot("fold-hidden-notices")

        // Whole again: over the list alone.
        tap(show, until: rail, "the rail again")
        chooseFold("Full list", until: slipRow)
        XCTAssertTrue(advice.waitForExistence(timeout: 30), "the advice over the list again")
        try await eventually("the advice in the list's column, once") {
            advice.frame.maxX <= slipRow.frame.maxX + 1 && app.descendants(matching: .any).matching(identifier: "notice Set up recovery").count == 1
        }
    }

    /// That `advice` stands beside the list (`beside`, the rail; nil where it is hidden), once,
    /// above `under`, what stands there.
    private func besideTheList(_ advice: XCUIElement, above under: XCUIElement, beside rail: XCUIElement?, _ what: String) {
        XCTAssertTrue(advice.waitForExistence(timeout: 30), "\(what): the advice beside the list")
        XCTAssertTrue(under.waitForExistence(timeout: 30), "\(what): what stands beside the list")
        XCTAssertEqual(app.descendants(matching: .any).matching(identifier: "notice Set up recovery").count, 1, "\(what): once")
        if let rail { XCTAssertGreaterThanOrEqual(advice.frame.minX, rail.frame.maxX, "\(what): beside the rail") }
        XCTAssertLessThanOrEqual(advice.frame.maxY, under.frame.minY + 1, "\(what): above what stands there")
    }

    /// The compact list reaches the rooms beyond the list's first ones, as the full list does:
    /// scrolled to its end, the rail asks for more, as the list does at its foot, and they come
    /// into the rail. With a page of twenty-four rooms (`--room-page`, the core's for tests) in
    /// place of two hundred, and twenty-six rooms: the two joined first are beyond the first
    /// page, and more than the screen holds before them, in the list and in the rail. (Made
    /// by three others, nine at most each: Synapse lets one account make ten rooms at once,
    /// then one a minute.) As the web's and Android's, where "Show more rooms" stands at the
    /// rail's end as at the list's.
    func testTheCompactListReachesBeyondItsFirstRooms() async throws {
        try XCTSkipUnless(UIDevice.current.userInterfaceIdiom == .pad, "side by side in any orientation: an iPad's")
        onItsSide()
        let lab = try Lab()
        let run = Lab.run
        let me = try await lab.register("ida\(run)", "ida-secret-1", signedIn: true)
        var makers: [Someone] = []
        for name in ["jon", "kit", "lou"] {
            makers.append(try await lab.register("\(name)\(run)", "\(name)-secret-1", signedIn: true))
        }
        var rooms: [String] = []
        for n in 1...26 {
            rooms.append(try await makers[(n - 1) / 9].createRoom(named: String(format: "Shelf %02d", n), invite: [me.userId]))
        }
        for room in rooms { try await me.join(room) }
        app.launchArguments += ["--room-page", "24"]
        signIn(lab, "ida\(run)", "ida-secret-1")
        XCTAssertTrue(app.buttons["room Shelf 26"].waitForExistence(timeout: 60), "the latest room in the list")
        notNowToSavingThePassword(seconds: 5)

        let rail = element("list-rail")
        chooseFold("Compact list", until: rail)
        XCTAssertTrue(app.buttons["rail Shelf 26"].waitForExistence(timeout: 30), "the latest room in the rail")
        shot("fold-compact-first-page")

        // Scrolled to its end: the rooms beyond the first page come into the rail there.
        let beyond = app.buttons["rail Shelf 01"]
        try await eventually("the oldest room, at the rail's end", seconds: 60) {
            if !beyond.exists { rail.swipeUp() }
            return beyond.exists
        }
        XCTAssertTrue(app.buttons["rail Shelf 02"].exists, "the other room beyond the first page, before it")
        shot("fold-compact-more")
        // And it opens as any room in the rail, lit there.
        tap(beyond, until: app.buttons["room-title"], "the room, from the rail")
        try await eventually("the room beside the rail") { app.buttons["room-title"].label.contains("Shelf 01") }
        chosen(beyond, "the room opened, lit in the rail")
    }

    /// The rail's buttons each have a name (the account, "List view", the search, the "+",
    /// each room's), to VoiceOver as well: read one after another as VoiceOver goes through
    /// them, "List view" as adjustable, with the way the list stands. Its swipes up and down
    /// there show the list whole and fold it to the rail again, without the menu. (iOS 27's
    /// VoiceOver for tests, XCUIVoiceOverService; on an older simulator, the names alone.)
    func testTheRailsButtonsAreNamedAndVoiceOverFoldsTheList() async throws {
        try XCTSkipUnless(UIDevice.current.userInterfaceIdiom == .pad, "side by side in any orientation: an iPad's")
        onItsSide()
        let lab = try Lab()
        let run = Lab.run
        let me = try await lab.register("wil\(run)", "wil-secret-1", signedIn: true)
        let pip = try await lab.register("pip\(run)", "pip-secret-1", signedIn: true)
        let (kiln, glaze) = ("Kiln \(run)", "Glaze \(run)")
        for name in [glaze, kiln] {
            let id = try await pip.createRoom(named: name, invite: [me.userId])
            try await me.join(id)
        }
        signIn(lab, "wil\(run)", "wil-secret-1")
        let kilnRow = app.buttons["room \(kiln)"]
        XCTAssertTrue(kilnRow.waitForExistence(timeout: 60), "the room in the list")
        notNowToSavingThePassword(seconds: 5)
        let rail = element("list-rail")
        chooseFold("Compact list", until: rail)
        let rooms = [kiln, glaze].map { app.buttons["rail \($0)"] }
        for room in rooms { XCTAssertTrue(room.waitForExistence(timeout: 30), "the room, in the rail") }

        // Named, each, and not by its drawing.
        let named = ["account": "Account", "list-view": "List view", "search-open": "Search", "start": "New chat, room or space"]
        for (id, name) in named {
            XCTAssertTrue(element(id).waitForExistence(timeout: 10), "the rail's \(id)")
            XCTAssertEqual(element(id).label, name, "the rail's \(id), to VoiceOver")
            XCTAssertLessThanOrEqual(element(id).frame.maxX, rail.frame.maxX + 1, "the rail's \(id), in the rail")
        }
        XCTAssertEqual(element("list-view").value as? String, "Compact list", "the way the list stands, as its value")
        for (room, name) in zip(rooms, [kiln, glaze]) { XCTAssertTrue(room.label.hasPrefix(name), "the room's name: \(room.label)") }
        let inRail = app.buttons.allElementsBoundByIndex.filter { $0.exists && $0.frame.width > 0 && $0.frame.maxX <= rail.frame.maxX + 1 }
        XCTAssertGreaterThanOrEqual(inRail.count, 5, "the rail's buttons")
        // (A menu's button holds a button of its own, with its drawing, in the same place: not a
        // stop of VoiceOver's, which reads the outer one. VoiceOver's own reading follows.)
        let labelled = inRail.filter { !$0.label.trimmingCharacters(in: .whitespaces).isEmpty }
        let unnamed = inRail.filter { button in
            button.label.trimmingCharacters(in: .whitespaces).isEmpty && !labelled.contains { $0.frame.contains(button.frame) }
        }
        XCTAssertTrue(unnamed.isEmpty, "buttons in the rail without a name: \(unnamed.map { "'\($0.identifier)' at \($0.frame)" }), in \(app.debugDescription)")
        let drawn = labelled.filter { ["sidebar.left", "magnifyingglass", "plus", "Sidebar Left", "Add"].contains($0.label) }
        XCTAssertTrue(drawn.isEmpty, "buttons in the rail named by their drawing: \(drawn.map { "'\($0.identifier)' \($0.label)" })")
        shot("fold-compact-named")

        // VoiceOver: what it says of each, in turn; "List view" adjustable, its swipes folding.
        guard #available(iOS 27.0, *) else { return }
        let voiceOver = XCUIDevice.shared.voiceOverService
        try voiceOver.enable()
        addTeardownBlock { MainActor.assumeIsolated { _ = try? XCUIDevice.shared.voiceOverService.disable() } }
        // From the screen's first element (back until VoiceOver goes no further), each in turn.
        var first = (try? voiceOver.currentSpeech())?.utterance
        for _ in 0..<40 {
            guard let now = (try? voiceOver.moveBackward())?.utterance, now != first else { break }
            first = now
        }
        var said = first.map { [$0] } ?? []
        for _ in 0..<40 {
            guard let now = (try? voiceOver.moveForward())?.utterance, now != said.last else { break }
            said.append(now)
        }
        let heard = said.joined(separator: " | ")
        let reading = XCTAttachment(string: said.joined(separator: "\n"))
        reading.name = "voiceover-reading"
        reading.lifetime = .keepAlways
        add(reading)
        // Nothing read by its drawing, nor a button without a name.
        for now in said {
            XCTAssertFalse(now.localizedCaseInsensitiveContains("Split View") || now.hasPrefix("Button") || now.hasPrefix("plus"),
                           "VoiceOver reads a drawing or nothing: \(now), of \(heard)")
        }
        for name in ["Account", "List view", "Search", "New chat, room or space", kiln, glaze] {
            XCTAssertTrue(said.contains { $0.contains(name) }, "VoiceOver says \(name): \(heard)")
        }
        // Back to "List view", which VoiceOver says is adjustable, with its value. (Found again
        // after each swipe as well: the list whole has its own, in its bar, and VoiceOver's
        // place goes with the one that went.)
        func onListView() -> String {
            var now = (try? voiceOver.currentSpeech())?.utterance ?? ""
            var went = [now]
            // Back as far as VoiceOver goes (it says the same again, or nothing), then on.
            for _ in 0..<80 where !now.hasPrefix("List view") {
                guard let next = (try? voiceOver.moveBackward())?.utterance, next != now else { break }
                now = next
                went.append(now)
            }
            for _ in 0..<80 where !now.hasPrefix("List view") {
                guard let next = (try? voiceOver.moveForward())?.utterance, next != now else { break }
                now = next
                went.append(now)
            }
            let way = XCTAttachment(string: went.joined(separator: "\n"))
            way.name = "voiceover-to-list-view"
            way.lifetime = .keepAlways
            add(way)
            return now.hasPrefix("List view") ? now : "\(now) (went through: \(went.joined(separator: " | ")))"
        }
        let onView = onListView()
        XCTAssertTrue(onView.hasPrefix("List view"), "VoiceOver on List view: \(onView); went through \(heard)")
        XCTAssertTrue(onView.contains("Compact list"), "its value, said: \(onView)")
        XCTAssertTrue(onView.localizedCaseInsensitiveContains("adjustable"), "adjustable, said: \(onView)")
        // A swipe up: the list whole, VoiceOver still on its "List view" (now in the bar over
        // it); a swipe down: the rail again; another: the list hidden, VoiceOver on "Show the
        // list" (ListFold.swift, FoldSwiped).
        app.swipeUp()
        XCTAssertTrue(kilnRow.waitForExistence(timeout: 10), "VoiceOver's swipe up: the list whole")
        XCTAssertTrue(rail.waitForNonExistence(timeout: 10), "no rail")
        try await Task.sleep(for: .seconds(4))
        let onWhole = (try? voiceOver.currentSpeech())?.utterance ?? ""
        XCTAssertTrue(onWhole.hasPrefix("List view") && onWhole.contains("Full list"), "VoiceOver's place, over the list whole: \(onWhole)")
        app.swipeDown()
        XCTAssertTrue(rail.waitForExistence(timeout: 10), "VoiceOver's swipe down: the rail again")
        try await Task.sleep(for: .seconds(4))
        let onRail = (try? voiceOver.currentSpeech())?.utterance ?? ""
        XCTAssertTrue(onRail.hasPrefix("List view") && onRail.contains("Compact list"), "VoiceOver's place, on the rail: \(onRail)")
        app.swipeDown()
        XCTAssertTrue(app.buttons["show-list"].waitForExistence(timeout: 10), "VoiceOver's swipe down: the list hidden")
        try await Task.sleep(for: .seconds(4))
        let onShow = (try? voiceOver.currentSpeech())?.utterance ?? ""
        XCTAssertTrue(onShow.hasPrefix("Show the list"), "VoiceOver's place, the list hidden: \(onShow)")
        try? voiceOver.disable()
    }

    /// With less motion asked for (`--reduce-motion`, as Reduce Motion in the device's
    /// settings), the list goes from one way to another at once, never drawn at a width between
    /// (`--tell-motion`, MotionTold.swift); without it, it moves (Motion.standard(), Tokens.swift).
    /// As Apple's guidance has it for what slides and resizes, and the web and Android.
    func testTheListFoldsAtOnceWithLessMotion() async throws {
        try XCTSkipUnless(UIDevice.current.userInterfaceIdiom == .pad, "side by side in any orientation: an iPad's")
        onItsSide()
        let lab = try Lab()
        let run = Lab.run
        let me = try await lab.register("xia\(run)", "xia-secret-1", signedIn: true)
        let pip = try await lab.register("pip\(run)", "pip-secret-1", signedIn: true)
        let kiln = "Kiln \(run)"
        let kilnId = try await pip.createRoom(named: kiln, invite: [me.userId])
        try await me.join(kilnId)
        app.launchArguments += ["--tell-motion"]
        signIn(lab, "xia\(run)", "xia-secret-1")
        let kilnRow = app.buttons["room \(kiln)"]
        XCTAssertTrue(kilnRow.waitForExistence(timeout: 60), "the room in the list")
        notNowToSavingThePassword(seconds: 5)
        let moved = element("fold-motion")
        XCTAssertTrue(moved.waitForExistence(timeout: 10), "what the app tells of the list's moving")
        let rail = element("list-rail")
        let show = app.buttons["show-list"]

        // Without: it moves.
        let before = Int(moved.label) ?? -1
        chooseFold("Compact list", until: rail)
        let asked = Date.now
        while (Int(moved.label) ?? 0) <= before, Date.now.timeIntervalSince(asked) < 10 { try await Task.sleep(for: .milliseconds(250)) }
        XCTAssertGreaterThan(Int(moved.label) ?? 0, before, "the list's column moving to the rail: \(moved.value as? String ?? "")")
        let moving = "\(moved.label) between, \(moved.value as? String ?? "")"
        chooseFold("Full list", until: kilnRow)
        XCTAssertTrue(rail.waitForNonExistence(timeout: 10), "no rail")

        // With: at once, each way.
        app.terminate()
        app.launchArguments = app.launchArguments.filter { $0 != "--forget-everything" } + ["--reduce-motion"]
        app.launch()
        XCTAssertTrue(kilnRow.waitForExistence(timeout: 60), "the list, on coming back")
        XCTAssertTrue(moved.waitForExistence(timeout: 10), "what the app tells of the list's moving")
        XCTAssertEqual(moved.label, "0", "nothing moved yet")
        chooseFold("Compact list", until: rail)
        chooseFold("Hide the list", until: show)
        tap(show, until: rail, "the rail again")
        chooseFold("Full list", until: kilnRow)
        try await Task.sleep(for: .seconds(1))
        XCTAssertEqual(moved.label, "0", "drawn at a width between two of the list's, with less motion asked for: \(moved.value as? String ?? "")")
        // (What was seen, kept with the results.)
        let seen = XCTAttachment(string: "moved, then at once: \(moving); \(moved.value as? String ?? "")")
        seen.name = "fold-motion"
        seen.lifetime = .keepAlways
        add(seen)
    }

    /// Chooses how the list stands from its "List view" menu, until `then` is there.
    private func chooseFold(_ name: String, until then: XCUIElement) {
        let view = element("list-view")
        let choice = app.buttons[name]
        for _ in 0..<3 where !then.exists {
            XCTAssertTrue(view.waitForExistence(timeout: 30), "the list's view")
            notNowToSavingThePassword(seconds: 0)
            view.tap()
            XCTAssertTrue(choice.waitForExistence(timeout: 10), name)
            choice.tap()
            if then.waitForExistence(timeout: 10) { return }
        }
        XCTAssertTrue(then.waitForExistence(timeout: 30), name)
    }

    /// Whether a row of the list stands at the start, before the message that says `text`.
    private func standsBefore(_ row: XCUIElement, _ text: String) -> Bool {
        let said = message(text)
        return row.exists && said.exists && row.isHittable && row.frame.maxX <= said.frame.minX
    }
}
