import XCTest

/// A space looked at closely, from the chips above the list (SpaceInfo.swift): its rooms and
/// the spaces inside it, its people, how it is run, the rooms put in it and taken out; and
/// leaving it, with the rooms chosen (LeaveSpace.swift). As the web's spaces.spec.ts and
/// Android's SpacesTest.
///
/// Pictures: `space-page`, `space-inside`, `leave-space-rooms`, `leave-space-asked`,
/// `leave-space-stuck`, `space-settings`, `space-security`, `space-roles`, `space-people`,
/// `space-add-room`, `space-rooms`, and of a space with more rooms, some in light and in dark,
/// `space-page-many`, `space-settings-many`, `leave-space-many`, `leave-space-asked-many`,
/// `leave-space-answer-many`; and with the largest text `-large`.
final class SpacesTests: RoomTest {
    /// Back on the sheet, whose bar is the last one: the list's is behind it.
    private func backInSheet(to target: XCUIElement, _ what: String) {
        let bars = app.navigationBars
        bars.element(boundBy: bars.count - 1).buttons.element(boundBy: 0).tap()
        XCTAssertTrue(target.waitForExistence(timeout: 30), what)
    }

    /// Chooses the space above the list, and touches it again for its page.
    private func openSpace(_ name: String) {
        let chip = app.buttons["space \(name)"]
        XCTAssertTrue(chip.waitForExistence(timeout: 60), "\(name) above the list")
        XCTAssertFalse(app.buttons["space-info"].exists, "no way to its page before it is chosen")
        tap(chip, until: app.buttons["space-info"], "\(name), chosen")
        tap(chip, until: element("space-members"), "the page of \(name)")
        XCTAssertEqual(element("space-name").label, name)
    }

    private func ticked(_ name: String) -> Bool { element("leave-too \(name)").isSelected }

    func testASpacesPageHoldsItsRoomsAndTheSpacesInsideIt() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "ira\(run)"
        let mine = try await lab.register(me, "ira-secret-1", signedIn: true)
        let ben = try await lab.register("ben\(run)", "ben-secret-1", signedIn: true)
        let wheel = try await ben.createPublicRoom(named: "Wheel", alias: "wheel-\(run)")
        let glaze = try await ben.createPublicRoom(named: "Glaze", alias: "glaze-\(run)")
        let kiln = try await ben.createSpace(named: "Kiln", alias: "kiln-\(run)", children: [glaze])
        let studio = try await ben.createSpace(named: "Studio", invite: [mine.userId], children: [wheel, kiln])
        // The two spaces hold each other: there is no going round.
        try await ben.setState("m.space.child", key: studio, ["via": [ben.server]], in: kiln)
        for id in [studio, wheel] { try await mine.join(id) }

        signIn(lab, me, "ira-secret-1")
        openSpace("Studio")
        XCTAssertTrue(element("space-holds Wheel").waitForExistence(timeout: 30), "its room")
        XCTAssertFalse(element("space-holds Glaze").exists, "not the room of the space inside it")
        shot("space-page")
        let inside = element("space-inside Kiln")
        reach(inside, "the space inside it")
        let joinIt = app.buttons["join-space"]
        tap(inside, until: joinIt, "the way into the space inside it")
        try await eventually("its name") { self.element("space-name").label == "Kiln" }
        XCTAssertTrue(element("space-holds Glaze").waitForExistence(timeout: 30), "its room")
        XCTAssertFalse(element("space-inside Studio").exists, "not the way round")
        for id in ["space-settings", "leave-space", "people-row"] { XCTAssertFalse(element(id).exists, "nothing of how it is run: \(id)") }
        shot("space-inside")
        tap(joinIt, until: element("leave-space"), "the way out of it, once joined")
        let joined = try await mine.joinedRooms()
        XCTAssertTrue(joined.contains(kiln), "in it, as the server has it")

        // One step back at a time; the space above the list is still Studio.
        backInSheet(to: element("space-inside Kiln"), "Studio's page again")
        XCTAssertEqual(element("space-name").label, "Studio")
        let open = app.buttons["space-open Wheel"]
        reach(open, "the room I am in")
        tap(open, until: element("composer"), "the conversation")
        back()
        let info = app.buttons["space-info"]
        XCTAssertTrue(info.waitForExistence(timeout: 30), "the list, with Studio chosen")
        XCTAssertTrue(app.buttons["space Studio"].isSelected)
        tap(info, until: inside, "Studio's page from the button beside the chips")
        reach(inside, "the space inside it")
        let join = app.buttons["space-join Glaze"]
        tap(inside, until: join, "the room I am not in")
        reach(join, "the room I am not in")
        tap(join, until: element("composer"), "the conversation joined")
        let all = try await mine.joinedRooms()
        XCTAssertEqual(Set(all), [studio, kiln, wheel, glaze])
    }

    func testASpaceIsLeftWithTheRoomsTicked() async throws {
        let lab = try Lab()
        guard let proxy = ProcessInfo.processInfo.environment["SMALTINO_PROXY"], !proxy.isEmpty else {
            throw XCTSkip("without the lab proxy")
        }
        let run = Lab.run
        let me = "ira\(run)"
        let mine = try await lab.register(me, "ira-secret-1", signedIn: true)
        let ben = try await lab.register("ben\(run)", "ben-secret-1", signedIn: true)
        var rooms: [String: String] = [:]
        for name in ["Clay", "Glaze", "Kiln", "Invited"] { rooms[name] = try await ben.createRoom(named: name, invite: [mine.userId]) }
        let elsewhere = try await ben.createRoom(named: "Elsewhere", invite: [mine.userId])
        let studio = try await ben.createSpace(named: "Studio", invite: [mine.userId], children: Array(rooms.values))
        let (clay, glaze, kiln) = (rooms["Clay"]!, rooms["Glaze"]!, rooms["Kiln"]!)
        for id in [studio, clay, glaze, kiln, elsewhere] { try await mine.join(id) }
        let all: Set = [studio, clay, glaze, kiln, elsewhere]

        signIn(Lab(through: proxy), me, "ira-secret-1")
        openSpace("Studio")
        let leave = element("leave-space")
        let question = element("leave-space-question")
        let next = app.buttons["leave-space-next"]
        reach(leave, "leaving it")
        tap(leave, until: element("leave-too Clay"), "what else can be left")
        XCTAssertEqual(question.label, "Leave Studio?")
        for name in ["Clay", "Glaze", "Kiln"] { XCTAssertFalse(ticked(name), "\(name), not ticked") }
        XCTAssertFalse(element("leave-too Invited").exists || element("leave-too Elsewhere").exists, "no invitation, nor a room elsewhere")
        shot("leave-space-rooms")
        element("leave-too Clay").tap()
        element("leave-too Kiln").tap()
        try await eventually("two ticked") { self.ticked("Clay") && self.ticked("Kiln") && !self.ticked("Glaze") }
        tap(next, until: element("leave-named Clay"), "the last question")
        XCTAssertTrue(showing("Leave Studio and 2 rooms?").exists)
        XCTAssertTrue(showing("Only an invitation brings you back").exists, "what cannot be undone")
        shot("leave-space-asked")
        // The way back, and out: nothing was left.
        backInSheet(to: next, "the rooms again")
        XCTAssertTrue(ticked("Clay"), "still ticked")
        app.buttons["leave-space-cancel"].tap()
        XCTAssertTrue(question.waitForNonExistence(timeout: 30), "the question gone")
        let before = try await mine.joinedRooms()
        XCTAssertEqual(Set(before), all)

        // One is refused: it is named, the other is left, and the space is not.
        let mark = clay.dropFirst().split(separator: ":")[0]
        let refused = try await rule(proxy, ["action": "answer", "path": "/rooms/[^/]*\(mark)[^/]*/leave", "status": 403,
                                             "json": ["errcode": "M_FORBIDDEN", "error": "Stay here."]])
        tap(leave, until: element("leave-too Clay"), "what else can be left")
        element("leave-too Clay").tap()
        element("leave-too Kiln").tap()
        let confirm = element("leave-space-confirm")
        tap(next, until: element("leave-named Clay"), "the last question")
        reach(confirm, "the answer, after all it is about")
        confirm.tap()
        let stuck = element("not-left Clay")
        XCTAssertTrue(stuck.waitForExistence(timeout: 30), "the room that was not left")
        XCTAssertTrue(stuck.label.contains("Stay here."), "why: \(stuck.label)")
        XCTAssertEqual(question.label, "You are still in Studio")
        XCTAssertEqual(element("leave-space-left").label, "You left 1 room.")
        shot("leave-space-stuck")
        let halfway = try await mine.joinedRooms()
        XCTAssertEqual(Set(halfway), all.subtracting([kiln]))

        // Again: only that one is ticked; now it goes, and the space with it.
        try await noMore(proxy, refused)
        tap(app.buttons["leave-space-again"], until: element("leave-too Clay"), "what can be left now")
        XCTAssertTrue(ticked("Clay") && !ticked("Glaze"), "only the one refused")
        XCTAssertFalse(element("leave-too Kiln").exists, "left already")
        tap(next, until: element("leave-named Clay"), "the last question")
        XCTAssertTrue(showing("Leave Studio and 1 room?").exists)
        reach(confirm, "the answer, after all it is about")
        confirm.tap()
        XCTAssertTrue(showing("You left Studio.").waitForExistence(timeout: 30), "that it was left")
        XCTAssertTrue(app.buttons["space Studio"].waitForNonExistence(timeout: 30), "the space gone from above the list")
        XCTAssertFalse(element("space-members").exists, "its page gone")
        XCTAssertTrue(app.buttons["room Glaze"].waitForExistence(timeout: 30), "still in Glaze")
        XCTAssertTrue(app.buttons["room Elsewhere"].waitForExistence(timeout: 30), "and elsewhere")
        let after = try await mine.joinedRooms()
        XCTAssertEqual(Set(after), [glaze, elsewhere])
    }

    func testASpaceIsRunFromItsPage() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "ira\(run)"
        let mine = try await lab.register(me, "ira-secret-1", signedIn: true)
        let ben = try await lab.register("ben\(run)", "ben-secret-1", signedIn: true)
        let studio = try await mine.createSpace(named: "Studio", invite: [ben.userId], children: [])
        try await ben.join(studio)
        // Levels between two roles, set elsewhere: they stay as they are.
        let initial = try await mine.state("m.room.power_levels", in: studio)
        var levels = try XCTUnwrap(initial)
        levels["kick"] = 75
        levels["redact"] = 65
        var events = levels["events"] as? [String: Any] ?? [:]
        events["m.room.topic"] = 70
        levels["events"] = events
        try await mine.setState("m.room.power_levels", levels, in: studio)

        signIn(lab, me, "ira-secret-1")
        openSpace("Studio")
        let settings = element("space-settings")
        tap(settings, until: element("space-edit"), "the space's settings")
        tap(element("space-edit"), until: element("edit-name"), "its name and topic")
        XCTAssertTrue(showing("Space name").exists, "called so")
        write("Ceramics classes", in: "edit-topic")
        // Renamed on another device meanwhile: saving the topic leaves that as it is.
        try await mine.setState("m.room.name", ["name": "Atelier"], in: studio)
        try await Task.sleep(for: .seconds(3))
        element("edit-save").tap()
        try await eventually("the new topic") { try await mine.state("m.room.topic", in: studio)?["topic"] as? String == "Ceramics classes" }
        let name = try await mine.state("m.room.name", in: studio)?["name"] as? String
        XCTAssertEqual(name, "Atelier")
        try await eventually("the new name on the page") { self.element("space-name").label == "Atelier" }
        tap(element("change-picture"), until: app.images.matching(identifier: "PXGGridLayout-Info").firstMatch, "the photos")
        app.images.matching(identifier: "PXGGridLayout-Info").firstMatch.tap()
        try await eventually("the picture chosen", seconds: 60) {
            (try await mine.state("m.room.avatar", in: studio)?["url"] as? String)?.hasPrefix("mxc://") == true
        }
        XCTAssertTrue(element("space-security").waitForExistence(timeout: 30))
        settle()
        shot("space-settings")

        let anyone = element("joining-anyone")
        tap(element("space-security"), until: anyone, "who may join")
        chosen(element("joining-invited"), "only who is invited")
        for id in ["history-head", "encrypt-room", "room-not-encrypted", "upgrade-room"] { XCTAssertFalse(element(id).exists, "nothing about messages: \(id)") }
        anyone.tap()
        chosen(anyone, "open to anyone")
        try await eventually("public") { try await mine.state("m.room.join_rules", in: studio)?["join_rule"] as? String == "public" }
        shot("space-security")
        backInSheet(to: element("space-roles"), "the settings again")
        let invite = element("level-invite")
        tap(element("space-roles"), until: invite, "who may do what")
        XCTAssertFalse(element("level-say").exists || element("level-delete").exists, "nothing about messages")
        let admins = app.buttons["Admins only"].firstMatch
        tap(invite, until: admins, "the choices")
        admins.tap()
        try await eventually("only admins may invite, the rest as it was") {
            guard let now = try await mine.state("m.room.power_levels", in: studio), let events = now["events"] as? [String: Any] else { return false }
            return now["invite"] as? Int == 100 && now["kick"] as? Int == 75 && now["redact"] as? Int == 65 && events["m.room.topic"] as? Int == 70
        }
        settle()
        shot("space-roles")
        backInSheet(to: element("space-security"), "the settings again")
        backInSheet(to: element("people-row"), "the space's page again")

        // Its people, as a room's: a role given, then taken out.
        let member = element("member ben\(run)")
        tap(element("people-row"), until: member, "its people")
        shot("space-people")
        let moderator = app.segmentedControls.buttons["Moderator"]
        tap(member, until: moderator, "Ben")
        XCTAssertFalse(element("person-slap").exists, "nobody is slapped in a space")
        moderator.tap()
        try await eventually("the new moderator") { try await mine.power(of: ben.userId, in: studio) == 50 }
        let remove = element("person-remove")
        reach(remove, "taking Ben out")
        XCTAssertTrue(remove.label.contains("Remove from space"), remove.label)
        let sure = app.alerts.buttons.matching(NSPredicate(format: "label BEGINSWITH 'Remove'")).firstMatch
        tap(remove, until: sure, "the question")
        sure.tap()
        try await eventually("Ben out") { try await mine.membership(of: ben.userId, in: studio).0 == "leave" }
        XCTAssertTrue(element("people-search").waitForExistence(timeout: 30), "the people again")
        backInSheet(to: element("people-row"), "the space's page again")

        // Its address, and the link to it.
        let address = try await mine.setAddress("atelier-\(run)", of: studio)
        let shown = element("info-address")
        XCTAssertTrue(shown.waitForExistence(timeout: 30), "its address")
        XCTAssertEqual(shown.label, address)
        shown.tap()
        XCTAssertTrue(showing("Address copied.").waitForExistence(timeout: 10), "that it was copied")
        app.buttons["head-share"].tap()
        XCTAssertTrue(app.otherElements["ActivityListView"].waitForExistence(timeout: 30), "the system's sheet, to share the link")
    }

    func testWhatAMemberMayNotDoInASpaceIsNotOffered() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "ira\(run)"
        let mine = try await lab.register(me, "ira-secret-1", signedIn: true)
        let ben = try await lab.register("ben\(run)", "ben-secret-1", signedIn: true)
        let wheel = try await ben.createPublicRoom(named: "Wheel", alias: "wheel-\(run)")
        let studio = try await ben.createSpace(named: "Studio", invite: [mine.userId], children: [wheel])
        let initial = try await ben.state("m.room.power_levels", in: studio)
        var levels = try XCTUnwrap(initial)
        levels["invite"] = 50
        try await ben.setState("m.room.power_levels", levels, in: studio)
        try await mine.join(studio)

        signIn(lab, me, "ira-secret-1")
        openSpace("Studio")
        XCTAssertTrue(element("head-share").exists, "sharing it")
        try await eventually("its people") { self.element("people-row").label.contains("People (2)") }
        XCTAssertFalse(element("head-invite").exists || element("head-add").exists, "no inviting, no adding")
        tap(element("space-settings"), until: element("space-roles"), "its settings")
        for id in ["space-edit", "change-picture", "space-rooms-row"] { XCTAssertFalse(element(id).exists, "not offered: \(id)") }
        let invite = element("level-invite")
        tap(element("space-roles"), until: invite, "who may invite, to look at")
        XCTAssertFalse(invite.isEnabled, "not to change")
        // Left on another device: its page closes, and the list has it no more.
        _ = try await lab.call("POST", "/_matrix/client/v3/rooms/\(studio)/leave", [:], token: mine.token)
        XCTAssertTrue(invite.waitForNonExistence(timeout: 30), "its pages gone")
        XCTAssertTrue(app.buttons["space Studio"].waitForNonExistence(timeout: 30), "gone from above the list")
        XCTAssertTrue(app.buttons["start"].waitForExistence(timeout: 30), "the list")
    }

    func testARoomIsPutInASpaceAndTakenOutAgain() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "ira\(run)"
        let mine = try await lab.register(me, "ira-secret-1", signedIn: true)
        let wheel = try await mine.createRoom(named: "Wheel", invite: [])
        let clay = try await mine.createRoom(named: "Clay", invite: [])
        let studio = try await mine.createSpace(named: "Studio", children: [wheel])
        let held = { try await mine.state("m.space.child", key: clay, in: studio)?["via"] != nil }
        let ruleBefore = try await mine.state("m.room.join_rules", in: clay)?["join_rule"] as? String

        signIn(lab, me, "ira-secret-1")
        openSpace("Studio")
        let choice = element("space-add-choice Clay")
        tap(app.buttons["head-add"], until: choice, "the room it does not hold")
        XCTAssertFalse(element("space-add-choice Wheel").exists || element("space-add-choice Studio").exists, "not the one it holds, nor a space")
        write("nothing like it", in: "space-add-search")
        XCTAssertTrue(showing("No room with that name.").waitForExistence(timeout: 30), "that there is none")
        element("space-add-search").typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: 15) + "cla")
        XCTAssertTrue(choice.waitForExistence(timeout: 30), "found")
        shot("space-add-room")
        let alert = app.alerts.firstMatch
        tap(choice, until: alert, "the question")
        XCTAssertTrue(alert.label.contains("Add Clay to Studio?"), alert.label)
        alert.buttons["Cancel"].tap()
        let not = try await held()
        XCTAssertFalse(not, "nothing done yet")
        tap(choice, until: alert, "the question again")
        alert.buttons["Add"].tap()
        // Back on the space's page, which has it now.
        XCTAssertTrue(element("space-holds Clay").waitForExistence(timeout: 30), "the room on the space's page")
        let now = try await held()
        XCTAssertTrue(now, "in it, as the server has it")

        tap(element("space-settings"), until: element("space-rooms-row"), "its settings")
        let take = app.buttons["space-take-out Clay"]
        tap(element("space-rooms-row"), until: take, "its rooms, to take out")
        XCTAssertEqual(take.label, "Take out: Clay")
        shot("space-rooms")
        tap(take, until: alert, "the question")
        XCTAssertTrue(alert.label.contains("Take Clay out of Studio?"), alert.label)
        alert.buttons["Take out"].tap()
        XCTAssertTrue(take.waitForNonExistence(timeout: 30), "taken out")
        try await eventually("out of it, as the server has it") { try await !held() }
        XCTAssertTrue(element("space-held Wheel").exists, "the other one stays")
        let ruleAfter = try await mine.state("m.room.join_rules", in: clay)?["join_rule"] as? String
        XCTAssertEqual(ruleBefore, ruleAfter, "who may join it, as it was")
        let joined = try await mine.joinedRooms()
        XCTAssertTrue(joined.contains(clay), "still in it")
    }

    /// At iOS's largest text: nothing of the page or the question is out of reach.
    func testASpaceAtTheLargestText() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "ira\(run)"
        let mine = try await lab.register(me, "ira-secret-1", signedIn: true)
        let ben = try await lab.register("ben\(run)", "ben-secret-1", signedIn: true)
        let long = "Wheel throwing on Thursday evenings"
        var rooms: [String] = []
        for name in [long, "Clay", "Glaze", "Kiln", "Shop floor", "Tools", "Bookings"] { rooms.append(try await ben.createRoom(named: name, invite: [mine.userId])) }
        let studio = try await ben.createSpace(named: "Studio for hand-built pottery", invite: [mine.userId], children: rooms)
        for id in rooms + [studio] { try await mine.join(id) }

        // At the usual size first, in light and in dark, the last question about all of them.
        signIn(lab, me, "ira-secret-1")
        let leave = element("leave-space")
        let all = element("leave-all")
        let next = app.buttons["leave-space-next"]
        let confirm = element("leave-space-confirm")
        for look in ["light", "dark"] {
            if look == "dark" { startAgain(in: look) }
            openSpace("Studio for hand-built pottery")
            settle()
            shot("space-page-many-\(look)")
            let settings = element("space-settings")
            reach(settings, "how it is run")
            tap(settings, until: element("space-security"), "its settings")
            settle()
            shot("space-settings-many-\(look)")
            backInSheet(to: settings, "its page again")
            reach(leave, "leaving it")
            tap(leave, until: all, "the rooms to tick")
            settle()
            shot("leave-space-many-\(look)")
            all.tap()
            tap(next, until: element("leave-named Bookings"), "the last question")
            settle()
            shot("leave-space-asked-many-\(look)")
            reach(confirm, "the answer, after all it is about")
            settle()
            shot("leave-space-answer-many-\(look)")
        }

        app.terminate()
        app.launchArguments = ["--mute", "-brightness", "light", "-UIPreferredContentSizeCategoryName", "UICTContentSizeCategoryAccessibilityXXXL"]
        app.launch()
        openSpace("Studio for hand-built pottery")
        settle()
        shot("space-page-large")
        reach(leave, "leaving it")
        shot("space-ways-large")
        tap(leave, until: element("leave-space-question"), "the question")
        reach(all, "all of its rooms")
        shot("leave-space-large")
        all.tap()
        next.tap()
        XCTAssertTrue(next.waitForNonExistence(timeout: 30), "the last question")
        settle()
        shot("leave-space-asked-large")
        reach(confirm, "the answer, after all it is about")
        XCTAssertTrue(confirm.isEnabled)
        settle()
        shot("leave-space-answer-large")
    }

    /// Tells the lab proxy a rule (scripts/lab-proxy.py), taken away as the test ends.
    private func rule(_ proxy: String, _ rule: [String: Any]) async throws -> Int {
        var request = URLRequest(url: URL(string: proxy + "/_proxy/rules")!)
        request.httpMethod = "POST"
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        request.httpBody = try JSONSerialization.data(withJSONObject: rule)
        let (data, _) = try await URLSession.shared.data(for: request)
        let id = (try JSONSerialization.jsonObject(with: data) as? [String: Any])?["id"] as? Int ?? -1
        addTeardownBlock { try? await noMore(proxy, id) }
        return id
    }
}

/// Takes a rule of the lab proxy away.
private func noMore(_ proxy: String, _ id: Int) async throws {
    var request = URLRequest(url: URL(string: proxy + "/_proxy/rules/\(id)")!)
    request.httpMethod = "DELETE"
    _ = try await URLSession.shared.data(for: request)
}
