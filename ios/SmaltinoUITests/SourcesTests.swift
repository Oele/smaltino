import XCTest

/// Developer mode, switched on in the settings (off until then): "View source" among what can
/// be done with a message shows the event as the server sent it (encrypted) and decrypted,
/// each to copy; "Developer tools" behind a room's info shows its ID, version and creator, its
/// state by kind and state key, and the account data, each leading to its JSON. As Android's
/// `SourcesTest` and the web's "developer mode shows what a message and a room are made of".
final class SourcesTests: FurnitureTest {
    func testDeveloperModeShowsWhatAMessageAndARoomAreMadeOf() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "ivy\(run)"
        let ivy = try await lab.register(me, "ivy-secret-1", signedIn: true)
        let jon = try await lab.register("jon\(run)", "jon-secret-1", signedIn: true)
        let myId = ivy.userId
        let room = "Sources \(run)"
        let roomId = try await jon.createSealedRoom(named: room, invite: [myId])
        // Account data of ivy's that the server keeps before she signs in here: her first sync
        // brings it.
        _ = try await lab.call("PUT", "/_matrix/client/v3/user/\(ivy.quoted(myId))/account_data/net.oele.test.ios",
                               ["set": "before"], token: ivy.token)

        signIn(lab, me, "ivy-secret-1")
        expandSection("Invites")
        let accept = app.buttons["accept \(room)"]
        XCTAssertTrue(accept.waitForExistence(timeout: 60), "the invitation to \(room)")
        tap(accept, until: element("composer"), "the conversation of \(room)")
        // Her own message, which the app encrypts.
        let words = "made of json"
        say(words)

        // Not offered until developer mode is on.
        press(message(words), until: element("action-reply"), "what can be done with the message")
        try await Task.sleep(for: .seconds(1))
        XCTAssertFalse(element("action-source").exists, "no View source yet")
        // (Put away by a touch over the sheet, as the other tests of a message's actions do.)
        let reply = element("action-reply")
        for _ in 0..<3 where reply.exists {
            app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.08)).tap()
            _ = reply.waitForNonExistence(timeout: 5)
        }
        XCTAssertFalse(reply.exists, "the actions, put away")
        touch(app.buttons["room-title"], until: element("people-row"), "the room's info")
        XCTAssertFalse(element("developer-row").exists, "no Developer tools yet")
        back()
        XCTAssertTrue(element("composer").waitForExistence(timeout: 30), "the conversation again")
        back()
        openSettings("about")
        let developer = toggle("developer-mode")
        XCTAssertFalse(isOn(developer), "off, as it comes")
        shot("devtools-setting")
        flip("developer-mode")
        XCTAssertTrue(isOn(developer), "on")
        closeAccount()
        tap(app.buttons["room \(room)"], until: element("composer"), "the conversation of \(room)")

        // The message's source: its IDs, then as the server sent it and decrypted.
        press(message(words), until: element("action-source"), "the way to its source")
        let source = element("action-source")
        if !source.isHittable { reach(source, "View source") }
        source.tap()
        let originalJSON = element("source-original-json")
        XCTAssertTrue(originalJSON.waitForExistence(timeout: 30), "the event as the server sent it")
        XCTAssertTrue(element("source-sender").label.contains(myId), element("source-sender").label)
        XCTAssertTrue(element("source-room-id").label.contains(roomId), element("source-room-id").label)
        XCTAssertTrue(element("source-event-id").label.contains("$"), element("source-event-id").label)
        let original = originalJSON.label
        XCTAssertTrue(original.contains(#""type": "m.room.encrypted""#) && original.contains(#""ciphertext""#), original)
        XCTAssertFalse(original.contains(words), "nothing of the words as sent: \(original)")
        shot("devtools-source")
        // The decrypted event, further down the page (a list draws only what is in sight).
        let copy = element("source-decrypted-copy")
        reach(copy, "the decrypted event's Copy")
        let decrypted = element("source-decrypted-json")
        XCTAssertTrue(decrypted.waitForExistence(timeout: 10), "the decrypted event")
        XCTAssertTrue(decrypted.label.contains(#""type": "m.room.message""#) && decrypted.label.contains(#""body": "\#(words)""#), decrypted.label)
        copy.tap()
        XCTAssertTrue(app.buttons["source-decrypted-copy"].label.contains("Copied") ||
            showing("Copied").waitForExistence(timeout: 10), "said that it was copied")
        app.buttons["source-close"].tap()
        XCTAssertTrue(element("event-source").waitForNonExistence(timeout: 10), "the source, closed")

        // The room's developer tools.
        touch(app.buttons["room-title"], until: element("people-row"), "the room's info")
        let row = element("developer-row")
        reach(row, "Developer tools")
        row.tap()
        let encryption = element("state-m.room.encryption")
        XCTAssertTrue(encryption.waitForExistence(timeout: 30), "the room's state")
        XCTAssertTrue(element("room-creator").label.contains(jon.userId), element("room-creator").label)
        XCTAssertTrue(element("room-id").label.contains(roomId), element("room-id").label)
        XCTAssertTrue(element("state-m.room.member").label.contains("2 events"), element("state-m.room.member").label)
        shot("devtools-room")
        // A kind of one event opens its JSON at once; one of several, their state keys first.
        encryption.tap()
        let json = element("source-json-json")
        XCTAssertTrue(json.waitForExistence(timeout: 10), "its JSON")
        XCTAssertTrue(json.label.contains(#""algorithm": "m.megolm.v1.aes-sha2""#), json.label)
        element("source-json-copy").tap()
        XCTAssertTrue(showing("Copied").waitForExistence(timeout: 10), "said that it was copied")
        back()
        let members = element("state-m.room.member")
        XCTAssertTrue(members.waitForExistence(timeout: 10), "the state again")
        reach(members, "m.room.member")
        members.tap()
        let mine = app.descendants(matching: .any).matching(NSPredicate(format: "identifier == 'state-key' AND label CONTAINS %@", myId)).firstMatch
        XCTAssertTrue(mine.waitForExistence(timeout: 10), "her state key")
        mine.tap()
        XCTAssertTrue(json.waitForExistence(timeout: 10), "her membership")
        XCTAssertTrue(element("source-key").label.contains(myId), element("source-key").label)
        XCTAssertTrue(json.label.contains(#""membership": "join""#), json.label)
        shot("devtools-json")
        back()
        back()
        // The rest of the state, further down the page (a list draws only what is in sight).
        for kind in ["m.room.create", "m.room.name", "m.room.power_levels"] {
            reach(element("state-\(kind)"), kind)
        }
        // The account data: what the server had before, as sync brought it.
        let kept = element("account-data-net.oele.test.ios")
        reach(kept, "the account data set before")
        kept.tap()
        XCTAssertTrue(json.waitForExistence(timeout: 10), "its JSON")
        XCTAssertTrue(json.label.contains(#""set": "before""#), json.label)
        back()
    }
}
