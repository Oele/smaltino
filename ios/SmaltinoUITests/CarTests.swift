import XCTest

/// In the car (CarPlay) and with Siri: the conversations listed for the car's screen, those
/// with something unread first; what is unread read out, with who wrote it and where; what
/// was read out marked as read (or unread again); and a message sent by voice, to a person,
/// to a group, or in reply in a conversation. And a message's notification may be shown in
/// the car.
///
/// Neither the car's screen nor Siri can be had in the simulator here: the app, started with
/// `--car-lab`, shows what the car's list would (as elements no one sees: worked out, and as
/// made of CarPlay's own items), how the car's scene is wired, and takes what Siri would be
/// asked in a small field, which its handlers of Siri's intents answer step by step as Siri
/// asks them (CarLab.swift). At the lab: the messages arrive, the room is read.
final class CarTests: AppTest {
    /// The car's scene, wired as CarPlay needs it (CarPlay.swift): declared in the app's
    /// Info.plist with its delegate; UIKit makes that of the declaration; the delegate answers
    /// what CarPlay calls on connecting and disconnecting; SwiftUI, whose delegate the app's is,
    /// configures that same delegate for a session of the car's; and the app's own delegate
    /// configures no scene. (Handed over by the app's delegate, the car's scene got no delegate
    /// from SwiftUI, "swiftui: none none" here, and CarPlay stopped the app as it opened in a
    /// car: 12 December 2026.) Signed out, the car's list says so.
    func testTheCarSceneIsWired() async throws {
        app.launchArguments += ["--car-lab"]
        app.launch()
        let scene = element("car-scene")
        XCTAssertTrue(scene.waitForExistence(timeout: 60), "how the car's scene is wired")
        XCTAssertEqual(scene.label, [
            "declared: CPTemplateApplicationScene Smaltino.CarPlayScene",
            "uikit: CPTemplateApplicationScene Smaltino.CarPlayScene",
            "answers: delegate, connect, disconnect, background, foreground",
            "swiftui: CPTemplateApplicationScene Smaltino.CarPlayScene",
            "app delegate configures scenes: no",
            "return: fresh once",
        ].joined(separator: " | "))
        try await eventually("the car's list, signed out") { element("car-items").label == "empty: Not signed in." }
    }


    /// Writes what Siri would be asked, and gives what the app's handlers answered, once they have.
    @discardableResult
    private func ask(_ request: String, timeout: TimeInterval = 60) async throws -> String {
        let field = element("siri-asked")
        XCTAssertTrue(field.waitForExistence(timeout: 30), "the field for Siri")
        for _ in 0..<3 {
            notNowToSavingThePassword(seconds: 0)
            field.tap()
            if field.value(forKey: "hasKeyboardFocus") as? Bool == true { break }
        }
        field.typeText(request + "\n")
        let said = element("siri-said")
        let start = "\(request) => "
        let until = Date().addingTimeInterval(timeout)
        while Date() < until {
            let label = said.label
            if label.hasPrefix(start), !label.hasSuffix("=> …") { return String(label.dropFirst(start.count)) }
            try await Task.sleep(for: .milliseconds(300))
        }
        XCTFail("no answer within \(Int(timeout)) s to: \(request) (\(said.label))")
        return ""
    }

    /// The car's list, row by row: name | unread N or read | below the name | time.
    private func carList() -> [String] {
        element("car-list").label.components(separatedBy: " ¶ ")
    }

    /// The row of the car's list for `name`.
    private func row(_ name: String) -> String? {
        carList().first { $0.hasPrefix("\(name) | ") }
    }

    /// Where `name` stands in the car's list.
    private func place(_ name: String) -> Int? {
        carList().firstIndex { $0.hasPrefix("\(name) | ") }
    }

    func testSiriReadsOutAnswersAndMarksAsRead() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "ada\(run)"
        let ada = try await lab.register(me, "ada-secret-1", signedIn: true)
        let tom = try await lab.register("tom\(run)", "tom-secret-1", signedIn: true)
        let him = "tom\(run)"
        // A room of a few, named; a conversation of two with Tom; and a room of Ada's own in
        // which nothing waits.
        let group = "Kiln \(run)"
        let groupId = try await tom.createRoom(named: group, invite: [ada.userId])
        try await ada.join(groupId)
        let direct = try await tom.createConversationForCalls(with: ada.userId, encrypted: false)
        try await ada.join(direct)
        _ = try await lab.call("PUT", "/_matrix/client/v3/user/\(ada.userId)/account_data/m.direct",
                               [tom.userId: [direct]], token: ada.token)
        let quiet = "Quiet \(run)"
        _ = try await ada.createRoom(named: quiet, invite: [])

        app.launchArguments += ["--car-lab"]
        signIn(lab, me, "ada-secret-1")
        XCTAssertTrue(app.buttons["room \(group)"].waitForExistence(timeout: 60), "the group, in the list")
        // Tom writes while the app is open, a message at a time: the device holds them all.
        // (Signed in after them, it would hold each room's newest alone, and count the rest
        // only once it has paged the room back to Ada's joining: unread_gaps.rs.)
        try await tom.send("The kiln is at 900 degrees.", to: groupId)
        XCTAssertTrue(showing("The kiln is at 900 degrees.").waitForExistence(timeout: 60), "Tom's first message, in the list")
        let glaze = try await tom.send("Bring the glaze.", to: groupId)
        XCTAssertTrue(showing("Bring the glaze.").waitForExistence(timeout: 60), "Tom's second message, in the list")
        try await tom.send("Are you on your way?", to: direct)
        XCTAssertTrue(showing("Are you on your way?").waitForExistence(timeout: 60), "Tom's message to Ada, in the list")

        // A message's notification may be shown in the car, and Siri reads it out with what
        // it finds of the room.
        let kind = element("message-kind")
        try await eventually("the kind of a message's notification") { kind.label.hasPrefix("message: carplay") }
        XCTAssertTrue(kind.label.contains("INSearchForMessagesIntent"), kind.label)

        // The car's list: what has something unread first (the latest written in first),
        // with how much, then the rest.
        try await eventually("the car's list, with what is unread") {
            row(him)?.hasPrefix("\(him) | unread 1 | 1 unread | ") == true
                && row(group)?.hasPrefix("\(group) | unread 2 | 2 unread | ") == true
                && row(quiet)?.hasPrefix("\(quiet) | read | - | ") == true
        }
        XCTAssertEqual(place(him), 0, "\(carList())")
        XCTAssertEqual(place(group), 1, "\(carList())")
        XCTAssertEqual(place(quiet), 2, "\(carList())")
        // The same, as made of CarPlay's own items for the car: none a favourite here; each
        // hands Siri its room, which it reads out or answers in.
        try await eventually("the car's items") {
            let items = element("car-items").label.components(separatedBy: " ¶ ")
            return items.count == carList().count && items.count >= 3
                && items[0].hasPrefix("\(him) | unread | - | 1 unread | ") && items[0].hasSuffix(" | \(direct)")
                && items[1].hasPrefix("\(group) | unread | - | 2 unread | ") && items[1].hasSuffix(" | \(groupId)")
                && items[2].hasPrefix("\(quiet) | read | - | - | ")
        }
        shot("car-list")

        // Read out: what is unread, with who wrote it and where (no group in a conversation
        // of two), in the order it was written, room by room.
        let all = try await ask("search")
        XCTAssertTrue(all.hasPrefix("success 3"), all)
        XCTAssertTrue(all.contains("\(him): Are you on your way?"), all)
        let inGroup = "\(him) in \(group): The kiln is at 900 degrees. ¶ \(him) in \(group): Bring the glaze."
        XCTAssertTrue(all.contains(inGroup), all)
        // From one person; in one group, by its name.
        let fromHim = try await ask("search from \(him)")
        XCTAssertTrue(fromHim.hasPrefix("success 3"), fromHim)
        let kiln = try await ask("search in \(group)")
        XCTAssertEqual(kiln, "success 2 ¶ \(inGroup)")

        // What was read out of the group, marked as read: the room is read up to Tom's last
        // message there, and stands after what is still unread in the car's list.
        let said2 = try await ask("read")
        XCTAssertEqual(said2, "success")
        try await eventually("the group, read at the lab") {
            try await tom.receipts(in: groupId).contains { $0.user == ada.userId && $0.type == "m.read" && $0.event == glaze }
        }
        try await eventually("the group, read in the car's list") {
            row(group)?.hasPrefix("\(group) | read | - | ") == true && place(him) == 0
        }
        let said3 = try await ask("search")
        XCTAssertEqual(said3, "success 1 ¶ \(him): Are you on your way?")

        // Sent by voice to Tom: the conversation of two with him, which is read then.
        let toHim = try await ask("send to \(him): On my way")
        XCTAssertEqual(toHim, "who: one(\(him)) | group: not required | confirm: ready | handle: success")
        try await eventually("the message to Tom, at the lab") {
            try await tom.events(in: direct).contains {
                $0["sender"] as? String == ada.userId && ($0["content"] as? [String: Any])?["body"] as? String == "On my way"
            }
        }
        try await eventually("the conversation with Tom, read in the car's list") {
            row(him)?.hasPrefix("\(him) | read | - | ") == true
        }
        let said4 = try await ask("search")
        XCTAssertEqual(said4, "success 0")

        // To the group, by its name; and in reply in a conversation, as from its notification.
        let toGroup = try await ask("send in \(group): The glaze is packed")
        XCTAssertEqual(toGroup, "who: not required | group: one(\(group)) | confirm: ready | handle: success")
        let reply = try await ask("send reply \(direct): See you soon")
        XCTAssertEqual(reply, "who: not required | group: not required | confirm: ready | handle: success")
        try await eventually("both messages, at the lab") {
            let there = try await tom.messages(in: groupId), here = try await tom.messages(in: direct)
            return there.contains("The glaze is packed") && here.contains("See you soon")
        }
        // Nobody of that name: nothing goes out.
        let nobody = try await ask("send to nobody\(run): hello")
        XCTAssertEqual(nobody, "who: none | group: not required | confirm: failure")
        shot("siri-sent")

        // Something new, read out from the conversation (as a touch on its row in the car's
        // list has Siri do), and marked unread again: the room stays marked in the list.
        try await tom.send("Parking is at the back.", to: direct)
        try await eventually("the conversation with Tom, unread again") { row(him)?.hasPrefix("\(him) | unread 1 | ") == true }
        let parking = try await ask("search reply \(direct)")
        XCTAssertEqual(parking, "success 1 ¶ \(him): Parking is at the back.")
        let said6 = try await ask("read")
        XCTAssertEqual(said6, "success")
        try await eventually("the conversation, read") { row(him)?.hasPrefix("\(him) | read | ") == true }
        let said7 = try await ask("unread")
        XCTAssertEqual(said7, "success")
        try await eventually("the conversation, marked unread") { row(him)?.hasPrefix("\(him) | unread 0 | - | ") == true }
        shot("car-list-after")
    }

    /// A touch on an encrypted group's row asks by room ID. In the car Siri spoke each
    /// writer's name alone. Check that the answer carries both writers' words in order.
    func testSiriReturnsBothWritersWordsInAnEncryptedGroup() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "ida\(run)", first = "jan\(run)", second = "kim\(run)"
        let ida = try await lab.register(me, "ida-secret-1")
        try await lab.register(first, "jan-secret-1")
        try await lab.register(second, "kim-secret-1")
        let jan = try await Peer.signIn(lab, first, "jan-secret-1")
        let kim = try await Peer.signIn(lab, second, "kim-secret-1")

        app.launchArguments += ["--car-lab"]
        signIn(lab, me, "ida-secret-1")
        XCTAssertTrue(showing("No conversations yet.").waitForExistence(timeout: 60), "an empty room list")
        let group = "Station \(run)"
        let roomId = try await jan.client.createRoom(name: group, invite: [ida.userId, kim.client.userId()],
                                                      encrypted: true, space: nil)
        try await eventually("Kim to be in the group", seconds: 60) {
            (try? await kim.client.joinRoom(roomId: roomId)) != nil
        }
        expandSection("Invites")
        tap(app.buttons["accept \(group)"], until: element("composer"), "the group")
        app.navigationBars.buttons.firstMatch.tap()
        XCTAssertTrue(app.buttons["room \(group)"].waitForExistence(timeout: 30), "back in the room list")

        let english = "The train leaves at three."
        let dutch = "De trein vertrekt van spoor zeven."
        let jans = try await jan.client.openTimeline(roomId: roomId, listener: CarUnheard())
        try await jans.sendText(text: english)
        XCTAssertTrue(showing(english).waitForExistence(timeout: 60), "Jan's message decrypted")
        let kims = try await kim.client.openTimeline(roomId: roomId, listener: CarUnheard())
        try await kims.sendText(text: dutch)
        XCTAssertTrue(showing(dutch).waitForExistence(timeout: 60), "Kim's message decrypted")
        try await eventually("both messages unread in the car") {
            row(group)?.hasPrefix("\(group) | unread 2 | ") == true
        }
        let heard = try await ask("search reply \(roomId)")
        XCTAssertEqual(heard, "success 2 ¶ \(first) in \(group): \(english) ¶ \(second) in \(group): \(dutch)")
    }

    /// What came while the app was out of sight (its core paused, and more came than one
    /// answer of the server holds) is read out in full as soon as Siri asks, once the core has
    /// caught up: not only the room's latest message.
    func testWhatCameWhileAwayIsReadOutInFull() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "eve\(run)"
        let eve = try await lab.register(me, "eve-secret-1", signedIn: true)
        let rex = try await lab.register("rex\(run)", "rex-secret-1", signedIn: true)
        let room = "Harbour \(run)"
        let roomId = try await rex.createRoom(named: room, invite: [eve.userId])
        try await eve.join(roomId)
        try await rex.send("The ferry is late.", to: roomId)

        app.launchArguments += ["--car-lab"]
        signIn(lab, me, "eve-secret-1")
        XCTAssertTrue(showing("The ferry is late.").waitForExistence(timeout: 60), "Rex's message, in the list")
        let said8 = try await ask("search")
        XCTAssertEqual(said8, "success 1 ¶ rex\(run) in \(room): The ferry is late.")
        let said9 = try await ask("read")
        XCTAssertEqual(said9, "success")
        try await eventually("the room, read") { row(room)?.hasPrefix("\(room) | read | ") == true }

        XCUIDevice.shared.press(.home)
        XCTAssertTrue(app.wait(for: .runningBackgroundSuspended, timeout: 30) || app.state == .runningBackground,
                      "the app, off the screen")
        let away = 12
        for n in 1...away { try await rex.send("Ferry news \(n).", to: roomId) }
        app.activate()
        // Asked at once: the answer waits until the core has what came.
        let heard = try await ask("search in \(room)")
        XCTAssertTrue(heard.hasPrefix("success \(away) ¶ "), heard)
        let lines = heard.components(separatedBy: " ¶ ").dropFirst()
        XCTAssertEqual(lines.first, "rex\(run) in \(room): Ferry news 1.")
        XCTAssertEqual(lines.last, "rex\(run) in \(room): Ferry news \(away).")
        shot("read-out-after-away")
    }
}

private final class CarUnheard: TimelineListener, @unchecked Sendable {
    func onUpdate(items: [TimelineItem]) {}
}
