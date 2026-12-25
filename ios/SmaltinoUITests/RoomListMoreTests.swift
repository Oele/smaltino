import XCTest

/// More of the room list: a space chosen above it, a space made from its "+" with a room
/// in it; and coming back, after a new start, to the conversation that was open and to what
/// was written in it and not sent.
final class RoomListMoreTests: RoomListTest {
    /// A space is no row of the list: it is chosen above it, narrows it down to its rooms
    /// once they are known (the list as it was until then), and offers those of its rooms one
    /// is not in yet; where they cannot be had, the list says so, with "Try again".
    func testASpaceNarrowsTheListDownAndOffersItsOtherRooms() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "zoe\(run)"
        let mine = try await lab.register(me, "zoe-secret-1", signedIn: true)
        let yke = try await lab.register("yke\(run)", "yke-secret-1", signedIn: true)
        let (wheel, glaze, elsewhere, studio) = ("Wheel room \(run)", "Glaze room \(run)", "Elsewhere \(run)", "Studio \(run)")
        let (annex, shed) = ("Annex \(run)", "Shed \(run)")
        let wheelId = try await yke.createPublicRoom(named: wheel, alias: "wheel-room-\(run)")
        let glazeId = try await yke.createPublicRoom(named: glaze, alias: "glaze-room-\(run)")
        let elsewhereId = try await yke.createPublicRoom(named: elsewhere, alias: "elsewhere-\(run)")
        try await yke.send("dipped twice", to: glazeId)
        let spaceId = try await yke.createSpace(named: studio, alias: "studio-\(run)", children: [wheelId, glazeId])
        for roomId in [elsewhereId, wheelId, spaceId] { try await mine.join(roomId) }

        // (Through the lab proxy where there is one: it holds the server's answers back below.)
        let proxy = spaceProxy()
        signIn(proxy.map { Lab(through: $0) } ?? lab, me, "zoe-secret-1")
        let (inWheel, inGlaze, inElsewhere) = (app.buttons["room \(wheel)"], app.buttons["room \(glaze)"], app.buttons["room \(elsewhere)"])
        XCTAssertTrue(inWheel.waitForExistence(timeout: 60), "a room of the space, in the list")
        XCTAssertTrue(inElsewhere.waitForExistence(timeout: 30), "a room of no space, in the list")

        // The space is offered above the list, and is not a row of the list itself.
        let chip = app.buttons["space \(studio)"]
        XCTAssertTrue(chip.waitForExistence(timeout: 30), "the space above the list")
        XCTAssertFalse(app.buttons["room \(studio)"].exists, "the space is no row of the list")
        XCTAssertTrue(app.buttons["space-all"].isSelected, "no space chosen at first")
        shot("spaces")

        // Chosen, it leaves its own rooms in the list, and offers the one not joined yet. While
        // the server is asked which rooms are the space's (its answer held back at the lab
        // proxy), the list stays as it was, under a loading bar at the foot of the spaces: not
        // emptied, nor rows that stand in for rooms. Then it narrows. (As on Android and the web.)
        var held: Int?
        if let proxy { held = try await spaceRule(proxy, ["action": "hold", "path": "/hierarchy", "times": 1, "seconds": 60], in: self) }
        chip.tap()
        if let proxy, let held {
            try await eventually("the space's rooms asked for") { try await spaceHolding(proxy, held) }
            XCTAssertTrue(element("loading-bar").waitForExistence(timeout: 10), "a loading bar")
            settle()
            XCTAssertTrue(inElsewhere.exists, "a room of no space, still in the list while the server is asked")
            XCTAssertTrue(inWheel.exists, "the space's room, still in the list")
            XCTAssertFalse(element("loading-rows").exists, "no rows that stand in for rooms")
            shot("space-narrow")
            try await spaceNoMore(proxy, held)
        }
        XCTAssertTrue(inElsewhere.waitForNonExistence(timeout: 30), "a room of no space, left out")
        XCTAssertTrue(inWheel.waitForExistence(timeout: 30), "the space's room, still there")
        XCTAssertFalse(inElsewhere.exists, "a room of no space, still left out")
        XCTAssertTrue(chip.isSelected, "the space, chosen")
        XCTAssertTrue(element("loading-bar").waitForNonExistence(timeout: 30), "the loading bar gone")
        let join = app.buttons["join \(glaze)"]
        XCTAssertTrue(join.waitForExistence(timeout: 30), "the space's other room, to join")
        XCTAssertEqual(join.label, "Join: \(glaze)")
        XCTAssertTrue(element("section-More in this space").exists, "under a heading of its own")
        shot("space-chosen")
        chooseRoomFilter("Rooms")
        XCTAssertTrue(inWheel.waitForExistence(timeout: 30), "a room matches both the Space and the Rooms filter")
        XCTAssertFalse(inElsewhere.exists)
        XCTAssertTrue(join.waitForNonExistence(timeout: 30), "an unjoined room appears only under All")
        chooseRoomFilter("DMs")
        XCTAssertTrue(showing("No conversations match this filter.").waitForExistence(timeout: 30))
        XCTAssertTrue(chip.isSelected, "choosing a quick filter preserves the Space")
        XCTAssertFalse(roomFilter("Rooms").isSelected)
        clearRoomFilters()
        XCTAssertTrue(join.waitForExistence(timeout: 30))
        // Joined, it is in the list, and at once no longer offered: also while the space, asked
        // again, does not answer.
        var again: Int?
        if let proxy { again = try await spaceRule(proxy, ["action": "hold", "path": "/hierarchy", "times": 1, "seconds": 60], in: self) }
        tap(join, until: message("dipped twice"), "the room, joined")
        try await eventually("in the room, as the server has it") { try await yke.joined(in: glazeId).contains(mine.userId) }
        back()
        XCTAssertTrue(inGlaze.waitForExistence(timeout: 30), "the joined room among the space's")
        if let proxy, let again {
            try await eventually("the space's rooms asked for again") { try await spaceHolding(proxy, again) }
            XCTAssertTrue(join.waitForNonExistence(timeout: 5), "not offered while it is in the list")
            XCTAssertTrue(inGlaze.exists, "in the list while the space is asked")
            try await spaceNoMore(proxy, again)
        }
        XCTAssertTrue(join.waitForNonExistence(timeout: 30), "nothing left to join")
        XCTAssertFalse(inElsewhere.exists, "the space still narrows the list down")

        // "All" brings the whole list back.
        app.buttons["space-all"].tap()
        XCTAssertTrue(inElsewhere.waitForExistence(timeout: 30), "the whole list again")
        XCTAssertTrue(inGlaze.exists)

        // The space's rooms that cannot be had: what went wrong, said where its rooms would be,
        // with "Try again"; not the whole list as if it were the space's, nor "none of its
        // rooms". Asked again, they come.
        if let proxy {
            let refused = try await spaceRule(proxy, ["action": "answer", "path": "/hierarchy", "status": 403,
                                                      "json": ["errcode": "M_FORBIDDEN", "error": "Not now."]], in: self)
            chip.tap()
            let failed = element("list-problem")
            XCTAssertTrue(failed.waitForExistence(timeout: 30), "what went wrong, in the list")
            XCTAssertTrue(failed.label.contains("Not now."), "in the server's words: \(failed.label)")
            XCTAssertTrue(app.buttons["try-again"].exists, "a way to try again")
            XCTAssertFalse(inElsewhere.exists, "a room of no space, not in the list")
            XCTAssertFalse(inWheel.exists, "the space's room, not taken for known")
            XCTAssertFalse(showing("You are in none of this space's rooms yet.").exists, "not said to be empty")
            shot("space-failed")
            try await spaceNoMore(proxy, refused)
            app.buttons["try-again"].tap()
            XCTAssertTrue(inWheel.waitForExistence(timeout: 30), "the space's room, asked again")
            XCTAssertTrue(inGlaze.exists)
            XCTAssertTrue(failed.waitForNonExistence(timeout: 30), "what went wrong, gone")
            XCTAssertFalse(inElsewhere.exists, "a room of no space, left out")
            app.buttons["space-all"].tap()
            XCTAssertTrue(inElsewhere.waitForExistence(timeout: 30), "the whole list again")
        }

        // An invitation to a space: accepted, it does not open as a conversation, but is
        // chosen above the list, with its room to join.
        let shedId = try await yke.createPublicRoom(named: shed, alias: "shed-\(run)")
        _ = try await yke.createSpace(named: annex, invite: [mine.userId], children: [shedId])
        expandSection("Invites")
        let accept = app.buttons["accept \(annex)"]
        XCTAssertTrue(accept.waitForExistence(timeout: 30), "the invitation to the other space")
        let other = app.buttons["space \(annex)"]
        tap(accept, until: other, "the other space above the list")
        try await eventually("the space that was joined, chosen") { other.isSelected }
        XCTAssertFalse(element("composer").exists, "a space does not open as a conversation")
        XCTAssertTrue(app.buttons["join \(shed)"].waitForExistence(timeout: 30), "its room, to join")
        XCTAssertFalse(inWheel.exists, "the other space's rooms are left out")
        shot("space-joined")
    }

    /// A space, from the "+": once it is made it is chosen above the list, and a room made
    /// then goes into it, where the space's members may join it uninvited.
    func testASpaceIsMadeFromThePlusAndARoomInIt() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "abe\(run)"
        let mine = try await lab.register(me, "abe-secret-1", signedIn: true)
        let bea = try await lab.register("bea\(run)", "bea-secret-1", signedIn: true)
        let (club, wheel) = ("Pottery club \(run)", "Wheel \(run)")

        signIn(lab, me, "abe-secret-1")
        XCTAssertTrue(showing("No conversations yet.").waitForExistence(timeout: 60), "an empty room list")

        // A space, with Bea invited: chosen above the list once it is made, and empty.
        start("space")
        write(club, in: "space-name")
        write(bea.userId, in: "people")
        tap(found("bea\(run)"), until: app.buttons["Do not invite bea\(run)"], "Bea among those to invite")
        shot("new-space")
        let chip = app.buttons["space \(club)"]
        tap(app.buttons["create-space"], until: chip, "the new space above the list")
        try await eventually("the new space, chosen") { chip.isSelected }
        XCTAssertTrue(showing("You are in none of this space's rooms yet.").waitForExistence(timeout: 30), "nothing in it yet")
        shot("space-made")
        try await eventually("Bea is invited to the space") { try await bea.invitations().count == 1 }
        let spaceId = try await bea.invitations()[0]
        let type = (await mine.state(of: spaceId, "m.room.create"))?["type"] as? String
        XCTAssertEqual(type, "m.space", "a space, as the server has it")

        // A room made now goes into the chosen space unless that is changed.
        start("room")
        XCTAssertTrue(showing("Members of the space can join it without being invited.").waitForExistence(timeout: 30),
                      "the space to make it in, chosen")
        let inSpace = element("in-space")
        let chosen = "\(inSpace.label) \(inSpace.value as? String ?? "")"
        XCTAssertTrue(chosen.contains(club), "which space that is: it says \"\(chosen)\"")
        write(wheel, in: "room-name")
        shot("new-room-in-space")
        tap(app.buttons["create-room"], until: element("composer"), "the new room")
        back()
        XCTAssertTrue(app.buttons["room \(wheel)"].waitForExistence(timeout: 30), "the room, among the space's")
        XCTAssertFalse(showing("You are in none of this space's rooms yet.").exists, "no longer empty")
        XCTAssertTrue(chip.isSelected, "the space, still chosen")

        // The space holds the room, and its members may join it: Bea, once she is in the
        // space, joins the room without having been invited to it.
        let wheelId = try await mine.joinedRooms().first { $0 != spaceId }
        let roomId = try XCTUnwrap(wheelId, "the room, as the server has it")
        try await eventually("the space says it holds the room") { await mine.state(of: spaceId, "m.space.child", roomId)?["via"] != nil }
        let rule = (await mine.state(of: roomId, "m.room.join_rules"))?["join_rule"] as? String
        XCTAssertEqual(rule, "restricted", "who may join: the space's members")
        try await bea.join(spaceId)
        try await bea.join(roomId)
        try await eventually("Bea is in the room") { try await bea.joined(in: roomId).contains(bea.userId) }
    }

    /// A public room is offered an address made from its name, as Element X offers one: it
    /// follows the name until it is written over, the server's part said after it. One that
    /// another room has is said at the field, and what was filled in stays to be changed.
    func testANewPublicRoomIsOfferedAnAddressFromItsName() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "ida\(run)"
        let mine = try await lab.register(me, "ida-secret-1", signedIn: true)
        // An address another room has already.
        _ = try await mine.createPublicRoom(named: "Taken \(run)", alias: "kiln-\(run)")
        let erase = { (count: Int) in String(repeating: XCUIKeyboardKey.delete.rawValue, count: count) }

        signIn(lab, me, "ida-secret-1")
        XCTAssertTrue(app.buttons["room Taken \(run)"].waitForExistence(timeout: 60), "the room list")
        start("room")
        write("Raku Firing \(run)", in: "room-name")
        // A private room has none to propose.
        let address = element("room-address")
        XCTAssertFalse(address.exists, "no address for a private room")
        let publicRoom = app.switches["public-room"]
        reach(publicRoom, "the switch for a public room")
        publicRoom.tap()
        reach(address, "the address, proposed")
        try await eventually("the address made from the name") { address.value as? String == "raku-firing-\(run)" }
        // The server's part is said after it, and not typed: there to be read, beside it.
        let serverPart = element("room-address-server")
        XCTAssertEqual(serverPart.label, ":\(mine.server)", "the server's part")
        XCTAssertGreaterThan(serverPart.frame.width, 40, "the server's part, to be read")
        XCTAssertGreaterThanOrEqual(serverPart.frame.minX, address.frame.maxX - 1, "the server's part, after the address")
        shot("new-room-public")
        // It follows the name.
        let name = element("room-name")
        name.tap()
        name.typeText(erase(40) + "Kiln \(run)")
        try await eventually("the address following the name") { address.value as? String == "kiln-\(run)" }

        // Taken: said at the field; what was filled in stays.
        let taken = element("room-address-problem")
        tap(app.buttons["create-room"], until: taken, "that the address is taken, at the field")
        XCTAssertEqual(taken.label, "Another room has this address. Choose another.")
        XCTAssertEqual(name.value as? String, "Kiln \(run)")
        XCTAssertEqual(address.value as? String, "kiln-\(run)")
        shot("new-room-address-taken")

        // Written over, it is made an address as it is typed, and the name no longer leads it.
        reach(address, "the address")
        address.tap()
        address.typeText(erase(40) + "Kiln Room \(run)!")
        try await eventually("the address as written, made one") { address.value as? String == "kiln-room-\(run)" }
        XCTAssertFalse(taken.exists, "the error gone once the address is changed")
        reach(name, "the room's name")
        name.tap()
        name.typeText(erase(40) + "Kiln room \(run)")
        XCTAssertEqual(address.value as? String, "kiln-room-\(run)")
        tap(app.buttons["create-room"], until: element("composer"), "the new room")

        // Its settings: anyone may join, by that address.
        tap(app.buttons["room-title"], until: element("room-settings"), "the room's info")
        tap(element("room-settings"), until: element("joining-anyone"), "the room's settings")
        try await eventually("anyone may join") { self.element("joining-anyone").isSelected }
        try await eventually("its address") { self.element("room-address").value as? String == "#kiln-room-\(run):\(mine.server)" }
    }

    /// What is written and not sent stays with its conversation, also over a new start of
    /// the app, which comes back to the conversation that was open; sent, it is kept no more.
    func testTheAppComesBackToTheOpenConversationAndToWhatWasWritten() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "ann\(run)"
        let mine = try await lab.register(me, "ann-secret-1", signedIn: true)
        let lou = try await lab.register("lou\(run)", "lou-secret-1", signedIn: true)
        let (kiln, wheel) = ("Kiln \(run)", "Wheel \(run)")
        let kilnId = try await lou.createRoom(named: kiln, invite: [mine.userId])
        let wheelId = try await lou.createRoom(named: wheel, invite: [mine.userId])
        try await lou.send("the kiln is hot", to: kilnId)
        try await lou.send("the wheel is free", to: wheelId)
        for roomId in [kilnId, wheelId] { try await mine.join(roomId) }

        signIn(lab, me, "ann-secret-1")
        let (inKiln, inWheel) = (app.buttons["room \(kiln)"], app.buttons["room \(wheel)"])
        let composer = element("composer")
        XCTAssertTrue(inWheel.waitForExistence(timeout: 60), "the rooms")

        // Written in one conversation, it is not in the other, and is there again on
        // coming back.
        tap(inWheel, until: message("the wheel is free"), "one conversation")
        composer.tap()
        composer.typeText("for the wheel, half")
        back()
        tap(inKiln, until: message("the kiln is hot"), "the other conversation")
        XCTAssertNotEqual(composer.value as? String, "for the wheel, half", "nothing written here yet")
        composer.tap()
        composer.typeText("for the kiln")
        back()
        tap(inWheel, until: message("the wheel is free"), "the first conversation again")
        XCTAssertEqual(composer.value as? String, "for the wheel, half", "what was written, still there")
        shot("draft")

        // Started again, the app comes back to the conversation that was open, with what
        // was written in it.
        app.terminate()
        app.launchArguments = []
        app.launch()
        XCTAssertTrue(message("the wheel is free").waitForExistence(timeout: 60), "the conversation that was open, after a restart")
        XCTAssertTrue(app.navigationBars[wheel].waitForExistence(timeout: 30), "its name over it")
        XCTAssertEqual(composer.value as? String, "for the wheel, half", "what was written, after a restart")
        shot("came-back")

        // Sent, it is no longer kept; the other conversation's words are still its own.
        back()
        tap(inKiln, until: message("the kiln is hot"), "the other conversation, after a restart")
        XCTAssertEqual(composer.value as? String, "for the kiln")
        app.buttons["send"].tap()
        XCTAssertTrue(message("for the kiln").waitForExistence(timeout: 30), "the message sent")
        try await eventually("Lou receives it") { try await lou.messages(in: kilnId).contains("for the kiln") }
        back()
        tap(inKiln, until: message("for the kiln"), "the conversation it was sent in")
        XCTAssertNotEqual(composer.value as? String, "for the kiln", "sent, and written no more")
        back()

        // With the list on screen when the app is closed, it is the list that comes back.
        app.terminate()
        app.launch()
        XCTAssertTrue(inWheel.waitForExistence(timeout: 60), "the list, after a restart from the list")
        tap(inWheel, until: message("the wheel is free"), "the first conversation")
        XCTAssertEqual(composer.value as? String, "for the wheel, half", "what was written there, still")

        // Signing out forgets what was written: signed in again, it is not there.
        back()
        tap(app.buttons["account"], until: app.buttons["sign-out"], "the account's menu")
        signOutHere()
        let username = app.textFields["username"]
        XCTAssertTrue(username.waitForExistence(timeout: 30), "the sign-in form after signing out")
        username.tap()
        username.typeText(me)
        app.secureTextFields["password"].tap()
        app.secureTextFields["password"].typeText("ann-secret-1")
        app.buttons["sign-in"].tap()
        postponeConfirmation()
        XCTAssertTrue(inWheel.waitForExistence(timeout: 60), "the rooms, signed in again")
        notNowToSavingThePassword()
        tap(inWheel, until: message("the wheel is free"), "the conversation, signed in again")
        XCTAssertNotEqual(composer.value as? String, "for the wheel, half", "what was written went with the sign-in")
    }

    /// Chooses `kind` from the "+" over the room list.
    private func start(_ kind: String) {
        let plus = app.buttons["start"]
        XCTAssertTrue(plus.waitForExistence(timeout: 30), "the + over the rooms")
        let choice = app.buttons["start-\(kind)"]
        tap(plus, until: choice, "what the + starts")
        choice.tap()
    }
}

/// The lab proxy that scripts/ios.sh starts for a run, if there is one.
private func spaceProxy() -> String? {
    ProcessInfo.processInfo.environment["SMALTINO_PROXY"].flatMap { $0.isEmpty ? nil : $0 }
}

/// Tells the lab proxy a rule (scripts/lab-proxy.py says what one can say); gives its ID. The
/// rule is taken away again when the test ends, however it ends: other tests use the proxy
/// after it.
@MainActor
private func spaceRule(_ proxy: String, _ rule: [String: Any], in test: XCTestCase) async throws -> Int {
    var request = URLRequest(url: URL(string: proxy + "/_proxy/rules")!)
    request.httpMethod = "POST"
    request.setValue("application/json", forHTTPHeaderField: "Content-Type")
    request.httpBody = try JSONSerialization.data(withJSONObject: rule)
    let (data, _) = try await URLSession.shared.data(for: request)
    let id = (try JSONSerialization.jsonObject(with: data) as? [String: Any])?["id"] as? Int ?? -1
    test.addTeardownBlock { spaceNoMoreNow(proxy, id) }
    return id
}

/// Takes one rule away, and lets go of what it holds, waiting for the proxy's answer (also in
/// a teardown block).
private func spaceNoMoreNow(_ proxy: String, _ id: Int) {
    var request = URLRequest(url: URL(string: proxy + "/_proxy/rules/\(id)")!)
    request.httpMethod = "DELETE"
    let done = DispatchSemaphore(value: 0)
    URLSession.shared.dataTask(with: request) { _, _, _ in done.signal() }.resume()
    _ = done.wait(timeout: .now() + 10)
}

/// Whether the rule with that ID keeps a request waiting now.
private func spaceHolding(_ proxy: String, _ id: Int) async throws -> Bool {
    let (data, _) = try await URLSession.shared.data(from: URL(string: proxy + "/_proxy/rules")!)
    let rules = try JSONSerialization.jsonObject(with: data) as? [[String: Any]] ?? []
    return rules.contains { $0["id"] as? Int == id && ($0["holding"] as? Int ?? 0) > 0 }
}

/// Takes one rule away, and lets go of what it holds.
private func spaceNoMore(_ proxy: String, _ id: Int) async throws {
    var request = URLRequest(url: URL(string: proxy + "/_proxy/rules/\(id)")!)
    request.httpMethod = "DELETE"
    _ = try await URLSession.shared.data(for: request)
}
