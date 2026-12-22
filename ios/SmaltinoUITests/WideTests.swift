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
        let view = app.buttons["list-view"]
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

    /// Chooses how the list stands from its "List view" menu, until `then` is there.
    private func chooseFold(_ name: String, until then: XCUIElement) {
        let view = app.buttons["list-view"]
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
