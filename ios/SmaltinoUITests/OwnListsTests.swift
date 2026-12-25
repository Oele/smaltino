import XCTest

/// The lists users make of their own conversations (OwnLists.swift): made from "New list",
/// filled from a conversation's menu, narrowed by a filter, renamed, moved and deleted; and
/// one that another app keeps as a tag. What is kept of it at the server is looked at from
/// there. As the web's lists.spec.ts and Android's OwnListsTest; how a renaming that broke off
/// is gone on with, and what becomes of a room that was upgraded or left, are the core's
/// (crates/smaltino-core/tests/own_lists.rs).
///
/// Pictures: `own-list-new`, `own-lists-of-a-room`, `own-list-menu`, `own-list-edit`,
/// `own-list-empty`, `own-list-delete`; and of several lists, in light, in dark and with the
/// largest text (`-light`, `-dark`, `-large`), `own-lists`, `own-lists-room`, `own-lists-edit`.
final class OwnListsTests: RoomListTest {
    private func list(_ name: String) -> XCUIElement { app.buttons["own-list \(name)"] }
    private func room(_ name: String) -> XCUIElement { app.buttons["room \(name)"] }
    private var more: XCUIElement { app.buttons["own-list-more"] }

    /// Chooses a list above the conversations, or (`shown` false) shows all again.
    private func choose(_ name: String, shown: Bool = true) {
        let chip = list(name)
        XCTAssertTrue(chip.waitForExistence(timeout: 30), "the list \(name)")
        reachChip(chip, name)
        still(chip)
        chip.tap()
        let changed = NSPredicate(format: shown ? "isSelected == true" : "isSelected == false")
        XCTAssertEqual(XCTWaiter().wait(for: [expectation(for: changed, evaluatedWith: chip)], timeout: 10), .completed, "\(name), \(shown ? "shown" : "no longer")")
    }

    /// Exactly these conversations in the list.
    private func holds(_ names: [String], of all: [String], _ what: String) async throws {
        try await eventually("\(what): \(names)") { all.allSatisfy { self.room($0).exists == names.contains($0) } }
    }

    private func ticked(_ id: String) -> Bool { element(id).isSelected }

    func testAListIsMadeFilledNarrowedRenamedAndDeleted() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "ira\(run)"
        let mine = try await lab.register(me, "ira-secret-1", signedIn: true)
        let ben = try await lab.register("ben\(run)", "ben-secret-1", signedIn: true)
        let rooms = ["Wheel", "Glaze", "Kiln"]
        var ids: [String: String] = [:]
        for name in rooms {
            ids[name] = try await ben.createRoom(named: name, invite: [mine.userId])
            try await mine.join(ids[name]!)
        }
        let (wheel, glaze, kiln) = (ids["Wheel"]!, ids["Glaze"]!, ids["Kiln"]!)

        signIn(lab, me, "ira-secret-1")
        try await holds(rooms, of: rooms, "all conversations")
        try await ben.send("The clay is ready", to: wheel)

        // Made from "New list", with one conversation; it is shown at once.
        let new = app.buttons["own-list-new"]
        let save = app.buttons["own-list-save"]
        XCTAssertTrue(new.waitForExistence(timeout: 30), "a new list")
        reachChip(new, "New list")
        still(new)
        XCTAssertFalse(more.exists, "nothing to do about a list before one is shown")
        tap(new, until: element("own-list-name"), "the new list's sheet")
        writeAtOnce("Work", in: "own-list-name")
        let first = element("own-list-room Glaze")
        reach(first, "a conversation to tick")
        first.tap()
        try await eventually("ticked") { self.ticked("own-list-room Glaze") }
        settle()
        shot("own-list-new")
        XCTAssertEqual(save.label, "Make list")
        tap(save, until: list("Work"), "the list")
        chosen(list("Work"), "the new list, shown")
        try await holds(["Glaze"], of: rooms, "the list")
        // Touched again, all conversations.
        choose("Work", shown: false)
        try await holds(rooms, of: rooms, "all conversations again")

        // From a conversation's menu into the list. What is unread in it is counted on its chip.
        tend("Wheel", "room-lists", says: "Lists…")
        let inIt = element("in-list Work")
        XCTAssertTrue(inIt.waitForExistence(timeout: 30), "the lists, to tick")
        XCTAssertFalse(inIt.isSelected)
        XCTAssertTrue(inIt.label.contains("1 conversation"), inIt.label)
        inIt.tap()
        try await eventually("in the list") { inIt.isSelected && inIt.label.contains("2 conversations") }
        settle()
        shot("own-lists-of-a-room")
        tap(app.buttons["room-lists-done"], until: list("Work"), "the conversations again")
        try await eventually("the tags, as the server has them") {
            let (one, two) = (try await mine.tags(of: wheel), try await mine.tags(of: glaze))
            return one == ["u.Work"] && two == ["u.Work"]
        }
        try await eventually("one unread, on its chip") { self.list("Work").label.contains("1 unread") }

        // The list, and in it only what a filter lets through. "Show all" is all of the list.
        choose("Work")
        try await holds(["Wheel", "Glaze"], of: rooms, "the list")
        chooseRoomFilter("Unread")
        try await holds(["Wheel"], of: rooms, "what is unread in it")
        chooseRoomFilter("Unread", selected: false)
        chooseRoomFilter("Favourites")
        XCTAssertTrue(showing("No conversations match this filter.").waitForExistence(timeout: 30))
        app.buttons["Show all"].firstMatch.tap()
        try await holds(["Wheel", "Glaze"], of: rooms, "all of the list")
        XCTAssertTrue(list("Work").isSelected, "still the list")

        // Renamed, with one conversation more and one less: it stays the one that is shown.
        // (Its menu from a long press on its chip here; from the dots beside the chips further on.)
        reachChip(list("Work"), "the list's chip")
        press(list("Work"), until: app.buttons["own-list-edit"], "what can be done with the list")
        settle()
        shot("own-list-menu")
        XCTAssertFalse(app.buttons["own-list-left"].isEnabled || app.buttons["own-list-right"].isEnabled, "nowhere to move the only list")
        tap(app.buttons["own-list-edit"], until: element("own-list-name"), "the list's sheet")
        XCTAssertTrue(element("own-list-room Wheel").waitForExistence(timeout: 30))
        XCTAssertTrue(ticked("own-list-room Wheel") && ticked("own-list-room Glaze") && !ticked("own-list-room Kiln"))
        element("own-list-room Glaze").tap()
        reach(element("own-list-room Kiln"), "the conversation not in it")
        element("own-list-room Kiln").tap()
        write(" & play", in: "own-list-name")
        XCTAssertEqual(element("own-list-name").value as? String, "Work & play")
        settle()
        shot("own-list-edit")
        tap(save, until: list("Work & play"), "the list by its new name")
        try await eventually("the renamed list, shown") { self.list("Work & play").isSelected && !self.list("Work").exists }
        try await holds(["Wheel", "Kiln"], of: rooms, "the list")
        try await eventually("the new tags, as the server has them") {
            let now = [try await mine.tags(of: wheel), try await mine.tags(of: glaze), try await mine.tags(of: kiln)]
            return now == [["u.Work & play"], [], ["u.Work & play"]]
        }

        // Another app's list, a tag, comes into the row. It holds nothing once its conversation
        // is taken out, which is said, with the way to put something in it.
        try await mine.tag(glaze, "u.Family")
        XCTAssertTrue(list("Family").waitForExistence(timeout: 30), "the other app's list")
        choose("Family")
        try await holds(["Glaze"], of: rooms, "the other app's list")
        // (The menu of the chip that is held, not of the first in the row: that has nowhere to go.)
        press(list("Family"), until: app.buttons["own-list-left"], "what can be done with it")
        settle()
        shot("own-list-menu-of-two")
        XCTAssertTrue(app.buttons["own-list-left"].isEnabled && !app.buttons["own-list-right"].isEnabled, "the last list's menu")
        app.buttons["own-list-left"].tap()
        try await eventually("moved to the front") { self.list("Family").frame.minX < self.list("Work & play").frame.minX }
        tend("Glaze", "room-lists", says: "Lists…")
        XCTAssertTrue(element("in-list Family").waitForExistence(timeout: 30))
        element("in-list Family").tap()
        try await eventually("out of it") { !self.element("in-list Family").isSelected }
        tap(app.buttons["room-lists-done"], until: element("own-list-empty"), "a list with nothing in it")
        settle()
        shot("own-list-empty")
        tap(app.buttons["Choose conversations"].firstMatch, until: element("own-list-name"), "its sheet")
        tap(app.buttons["cancel"], until: element("own-list-empty"), "the empty list again")

        // Deleted, after a last question: its conversations stay, and so does the other list.
        choose("Work & play")
        tap(more, until: app.buttons["own-list-delete"], "what can be done with it")
        let asked = app.alerts["Delete the list Work & play?"]
        tap(app.buttons["own-list-delete"], until: asked, "the last question")
        XCTAssertTrue(asked.staticTexts["Its conversations stay as they are."].exists)
        shot("own-list-delete")
        asked.buttons["Delete"].tap()
        XCTAssertTrue(list("Work & play").waitForNonExistence(timeout: 30), "the list, gone")
        try await holds(rooms, of: rooms, "all conversations")
        XCTAssertTrue(list("Family").exists, "the other list")
        try await eventually("no tag left, as the server has it") {
            let (one, two) = (try await mine.tags(of: wheel), try await mine.tags(of: kiln))
            return one.isEmpty && two.isEmpty
        }
    }

    /// Several lists, some with long names: in light, in dark, and at iOS's largest text, where
    /// nothing of them is out of reach.
    func testSeveralListsInEveryLook() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "ira\(run)"
        let mine = try await lab.register(me, "ira-secret-1", signedIn: true)
        let ben = try await lab.register("ben\(run)", "ben-secret-1", signedIn: true)
        let long = "Wheel throwing on Thursday evenings"
        for name in ["Clay", "Glaze", "Kiln", "Shop floor", "Tools", "Bookings"] {
            let id = try await ben.createRoom(named: name, invite: [mine.userId])
            try await mine.join(id)
            try await ben.send("About \(name)", to: id)
            if name != "Bookings" { try await mine.tag(id, "u.Work") }
            if name < "H" { try await mine.tag(id, "u.\(long)") }
            if name == "Tools" { try await mine.tag(id, "u.عائلة 👩‍🍳") }
        }

        signIn(lab, me, "ira-secret-1")
        for look in ["light", "dark", "large"] {
            if look != "light" {
                app.terminate()
                app.launchArguments = ["--mute", "-brightness", look == "dark" ? "dark" : "light"]
                if look == "large" { app.launchArguments += ["-UIPreferredContentSizeCategoryName", "UICTContentSizeCategoryAccessibilityXXXL"] }
                app.launch()
            }
            XCTAssertTrue(room("Bookings").waitForExistence(timeout: 60), "the conversations")
            choose("Work")
            try await eventually("the list") { self.room("Tools").exists && !self.room("Bookings").exists }
            XCTAssertTrue(more.exists && more.isHittable && app.buttons["conversation-filter-clear"].isHittable, "beside the chips")
            settle()
            shot("own-lists-\(look)")
            tend("Tools", "room-lists", says: "Lists…")
            XCTAssertTrue(element("in-list \(long)").waitForExistence(timeout: 30))
            settle()
            shot("own-lists-room-\(look)")
            reach(element("room-lists-new"), "a new list")
            tap(app.buttons["room-lists-done"], until: more, "the conversations again")
            tap(more, until: app.buttons["own-list-edit"], "what can be done with it")
            tap(app.buttons["own-list-edit"], until: element("own-list-name"), "its sheet")
            XCTAssertTrue(element("own-list-room Clay").waitForExistence(timeout: 30))
            settle()
            shot("own-lists-edit-\(look)")
            reach(element("own-list-room Bookings"), "the conversation not in it")
            tap(app.buttons["cancel"], until: more, "the list again")
            app.buttons["conversation-filter-clear"].tap()
            XCTAssertTrue(room("Bookings").waitForExistence(timeout: 30), "all conversations")
        }
    }
}
