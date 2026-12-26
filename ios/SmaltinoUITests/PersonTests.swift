import XCTest

/// A person's page: from the room's people, and from a touch on who sent a message. Their
/// role given, they taken out of the room, banned and let back; whether they are online;
/// writing to them, ignoring them, reporting them; and verifying them by comparing emoji.
final class PersonTests: RoomTest {
    /// Who runs a room gives someone a role, takes back an invitation, takes someone out,
    /// bans someone with why, and lifts the ban: each as the server has it afterwards.
    func testRolesRemovingBanningAndUnbanning() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "abe\(run)"
        try await lab.register(me, "abe-secret-1")
        let bea = try await lab.register("bea\(run)", "bea-secret-1", signedIn: true)
        let cy = try await lab.register("cy\(run)", "cy-secret-1", signedIn: true)
        let dot = try await lab.register("dot\(run)", "dot-secret-1", signedIn: true)
        let eli = try await lab.register("eli\(run)", "eli-secret-1")
        let myId = "@\(me):\(bea.server)"
        let room = "Throwing class \(run)"
        let roomId = try await bea.createRoom(named: room, invite: [myId, cy.userId, dot.userId, eli.userId])
        try await bea.promote(myId, in: roomId)
        try await cy.join(roomId)
        try await dot.join(roomId)
        try await bea.send("welcome", to: roomId)

        signIn(lab, me, "abe-secret-1")
        accept(room, saying: "welcome")
        touch(app.buttons["room-title"], until: element("people-row"), "the room's info")
        touch(element("people-row"), until: element("people-search"), "the room's people")
        XCTAssertTrue(showing("Admins (2)").waitForExistence(timeout: 30), "the two who run the room")
        XCTAssertTrue(showing("Members (2)").waitForExistence(timeout: 30), "the two who do not")
        XCTAssertTrue(showing("Invited (1)").waitForExistence(timeout: 30), "and the one invited")

        touch(element("member \(me)"), until: element("person-name"), "my own page")
        XCTAssertFalse(element("person-voice-call").exists, "no calling myself")
        XCTAssertFalse(element("person-video-call").exists)
        XCTAssertTrue(element("person-share").waitForExistence(timeout: 10), "my own address can be shared too")
        XCTAssertEqual(element("person-copy-link").label, "Copy link")
        back()
        XCTAssertTrue(element("people-search").waitForExistence(timeout: 30), "the people again")

        // Cy is given a role: a moderator, at once.
        touch(element("member cy\(run)"), until: element("person-name"), "Cy's page")
        let moderator = app.segmentedControls.buttons["Moderator"]
        XCTAssertTrue(moderator.waitForExistence(timeout: 30), "the roles to give")
        shot("person")
        moderator.tap()
        try await eventually("Cy a moderator, at Bea") { try await bea.power(of: cy.userId, in: roomId) == 50 }
        XCTAssertTrue(showing("Moderator").waitForExistence(timeout: 30), "said of Cy here")
        back()
        XCTAssertTrue(showing("Moderators (1)").waitForExistence(timeout: 30), "Cy among the moderators")

        // Eli's invitation is taken back: asked first.
        touch(element("member eli\(run)"), until: element("person-remove"), "Eli's page")
        XCTAssertEqual(element("person-remove").label, "Take back invitation")
        let takeBack = app.alerts.buttons["Take back"]
        touch(element("person-remove"), until: takeBack, "the question before taking it back", timeout: 10)
        takeBack.tap()
        try await eventually("Eli no longer invited, at Bea") { try await bea.invited(in: roomId).isEmpty }
        XCTAssertTrue(element("people-search").waitForExistence(timeout: 30), "the people again")
        XCTAssertTrue(showing("Invited (1)").waitForNonExistence(timeout: 30), "nobody invited any more")

        // Dot is taken out of the room: asked first.
        touch(element("member dot\(run)"), until: element("person-remove"), "Dot's page")
        XCTAssertEqual(element("person-remove").label, "Remove from room")
        let remove = app.alerts.buttons["Remove"]
        touch(element("person-remove"), until: remove, "the question before removing", timeout: 10)
        remove.tap()
        try await eventually("Dot out of the room, at Bea") { try await bea.membership(of: dot.userId, in: roomId).0 == "leave" }
        XCTAssertTrue(element("member dot\(run)").waitForNonExistence(timeout: 30), "Dot gone from the people")

        // Cy is banned, with why; and is then listed among the banned, with the reason.
        touch(element("member cy\(run)"), until: element("person-ban"), "Cy's page, with the way to ban")
        element("person-ban").tap()
        answer("glaze thief")
        app.alerts.buttons["Ban"].tap()
        try await eventually("Cy banned, and why, at Bea") {
            try await bea.membership(of: cy.userId, in: roomId) == ("ban", "glaze thief")
        }
        let banned = element("banned cy\(run)")
        XCTAssertTrue(banned.waitForExistence(timeout: 30), "Cy among the banned")
        XCTAssertTrue(showing("Banned (1)").exists, "how many are banned")
        XCTAssertTrue(banned.label.contains("glaze thief"), "and why: \(banned.label)")
        shot("banned")
        back()
        XCTAssertTrue(showing("1 banned").waitForExistence(timeout: 30), "word of the banned in the info")
        touch(element("people-row"), until: banned, "the people again")

        // From the list of the banned: why, and the ban lifted.
        touch(banned, until: element("person-unban"), "Cy's page, with the way to lift the ban")
        XCTAssertTrue(showing("Banned from this room. Reason: glaze thief").waitForExistence(timeout: 30), "why Cy is banned")
        element("person-unban").tap()
        try await eventually("the ban lifted, at Bea") { try await bea.membership(of: cy.userId, in: roomId).0 == "leave" }
        XCTAssertTrue(showing("Banned (1)").waitForNonExistence(timeout: 30), "nobody banned any more")

        // The conversation says each as what the user did, with why where it was said; a
        // change made by someone else names them.
        back()
        XCTAssertTrue(element("people-row").waitForExistence(timeout: 30), "the room's info again")
        back()
        XCTAssertTrue(element("composer").waitForExistence(timeout: 30), "the conversation again")
        for (line, what) in [("You withdrew eli\(run)'s invitation", "Eli's invitation taken back"),
                             ("You removed dot\(run)", "Dot taken out"),
                             ("You removed and banned cy\(run): glaze thief", "Cy banned, and why"),
                             ("You unbanned cy\(run)", "the ban lifted")] {
            reveal(showing(line), "\(what): \(line)")
        }
        try await bea.ban(dot.userId, saying: "fired the kiln\nempty", in: roomId)
        let byBea = "bea\(run) banned dot\(run): fired the kiln empty"
        XCTAssertTrue(showing(byBea).waitForExistence(timeout: 30), "Dot banned by Bea, by her name and why, in one line")
        shot("banned-by-someone-else")
    }

    /// A touch on who sent a message shows them: whether they are online; they are reported,
    /// written to in a conversation of two, and ignored, after which nothing they wrote is
    /// shown.
    func testSomeoneFromTheConversationOnlineReportedWrittenToAndIgnored() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "fay\(run)"
        try await lab.register(me, "fay-secret-1")
        let mine = try await lab.login(me, "fay-secret-1")
        let gus = try await lab.register("gus\(run)", "gus-secret-1", signedIn: true)
        try await gus.setPicture(pngOf(.systemTeal, width: 300, height: 300), mime: "image/png")
        // Gus is online: a device of his that is connected, as an app is.
        let online = try await Peer.signIn(lab, "gus\(run)", "gus-secret-1")
        let room = "Slip and score \(run)"
        let roomId = try await gus.createRoom(named: room, invite: [mine.userId])
        try await gus.send("hello from gus", to: roomId)

        signIn(lab, me, "fay-secret-1")
        accept(room, saying: "hello from gus")

        // His page, over the conversation: who he is, and that he is online.
        touchSender(of: "hello from gus")
        XCTAssertTrue(element("person-name").waitForExistence(timeout: 30), "Gus's page")
        XCTAssertEqual(element("person-id").label, gus.userId)
        XCTAssertEqual(element("person-voice-call").label, "Voice call")
        XCTAssertEqual(element("person-video-call").label, "Video call")
        let presence = element("person-presence")
        XCTAssertTrue(presence.waitForExistence(timeout: 60), "whether Gus is online")
        XCTAssertEqual(presence.label, "Online")
        shot("person-online")

        // A touch on his picture shows it by itself, whole; and back. Over its black the device's
        // clock is white, whatever the app's own screens are (light, here).
        let clock = CGRect(x: 20, y: 12, width: 100, height: 36)
        let before = try XCTUnwrap(lightAndDark(in: clock))
        touch(element("own-picture"), until: element("picture-alone"), "Gus's picture by itself")
        XCTAssertEqual(element("picture-alone").label, "gus\(run), full size")
        try await eventually("the clock in white over the black") {
            guard let now = lightAndDark(in: clock) else { return false }
            return now.light > 220 && now.dark < 40
        }
        shot("person-picture-alone")
        element("picture-close").tap()
        XCTAssertTrue(element("picture-alone").waitForNonExistence(timeout: 15), "his page again")
        try await eventually("the clock as it was") {
            guard let now = lightAndDark(in: clock) else { return false }
            return abs(now.light - before.light) < 30 && abs(now.dark - before.dark) < 30
        }

        // Reported to those who run the server, with why.
        reach(element("report-person"), "reporting Gus")
        element("report-person").tap()
        XCTAssertTrue(showing("Report gus\(run)?").waitForExistence(timeout: 30), "the question")
        answer("rings at midnight")
        app.alerts.buttons["Report"].tap()
        XCTAssertTrue(showing("Reported.").waitForExistence(timeout: 30), "word that he was reported")

        // Written to: a conversation of the two, which Gus is invited to.
        element("person-message").tap()
        XCTAssertTrue(element("composer").waitForExistence(timeout: 60), "a conversation")
        XCTAssertTrue(message("hello from gus").waitForNonExistence(timeout: 30), "another one than the room's")
        try await eventually("an invitation to talk, at Gus") { try await !gus.invitations().isEmpty }
        // In a conversation of two, whether the other is online stands under their name.
        let title = element("room-title")
        let there = expectation(for: NSPredicate(format: "label CONTAINS 'Online'"), evaluatedWith: title)
        XCTAssertEqual(XCTWaiter().wait(for: [there], timeout: 60), .completed, "Gus online, over the conversation: \(title.label)")
        shot("person-conversation")

        // Back in the room, he is ignored: the account keeps that, and what he wrote is gone.
        back()
        touch(app.buttons["room \(room)"], until: message("hello from gus"), "the room again")
        touchSender(of: "hello from gus")
        let ignore = element("person-ignore")
        XCTAssertTrue(ignore.waitForExistence(timeout: 30), "the way to ignore Gus")
        XCTAssertEqual(ignore.label, "Ignore")
        ignore.tap()
        try await eventually("Gus ignored, as the account has it") { try await mine.ignored() == [gus.userId] }
        XCTAssertTrue(showing("Stop ignoring").waitForExistence(timeout: 30), "the way back")
        element("person-close").tap()
        XCTAssertTrue(message("hello from gus").waitForNonExistence(timeout: 60), "what Gus wrote, no longer shown")
        try await gus.send("are you there", to: roomId)
        XCTAssertFalse(message("are you there").waitForExistence(timeout: 8), "nor what he writes now")
        shot("ignored")
        _ = online
    }

    /// Two people verify each other. The one in the app asks, from the other's page among
    /// the people of a room they share; the request travels in a conversation between the
    /// two, which the other finds, joins and looks at. As Android's TrustTest.
    func testAskingAnotherPersonToVerify() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "ida\(run)"
        try await lab.register(me, "ida-secret-1")
        try await lab.register("jan\(run)", "jan-secret-1")
        let jan = try await Peer.signIn(lab, "jan\(run)", "jan-secret-1")
        try await eventually("Jan's device to vouch for itself", seconds: 60) { jan.security?.device == .verified }
        let atJan = PeerRooms()
        let watching = jan.client.subscribeRooms(listener: atJan)
        let myId = "@\(me):\(jan.client.userId().split(separator: ":", maxSplits: 1)[1])"

        signIn(lab, me, "ida-secret-1")
        // An account's first device vouches for itself; what it lacks is a recovery key.
        XCTAssertTrue(element("notice Set up recovery").waitForExistence(timeout: 60), "this device vouching for itself")

        let room = "Kiln \(run)"
        _ = try await jan.client.createRoom(name: room, invite: [myId], encrypted: true, space: nil)
        expandSection("Invites")
        let accept = app.buttons["accept \(room)"]
        XCTAssertTrue(accept.waitForExistence(timeout: 60), "the invitation to \(room)")
        touch(accept, until: element("composer"), "the conversation")

        // Asked from Jan's page, among the room's people.
        touch(app.buttons["room-title"], until: element("people-row"), "the room's info")
        touch(element("people-row"), until: element("member jan\(run)"), "the room's people")
        touch(element("member jan\(run)"), until: element("person-name"), "Jan's page")
        let verify = element("person-verify")
        XCTAssertTrue(verify.waitForExistence(timeout: 60), "the offer to verify Jan")
        verify.tap()
        XCTAssertTrue(showing("Waiting for jan\(run) to accept").waitForExistence(timeout: 60), "word that Jan is asked")
        XCTAssertTrue(showing("@jan\(run):").exists, "Jan's Matrix ID")

        // Jan finds the conversation the request came in, joins it and looks at it.
        try await eventually("the invitation to talk, at Jan", seconds: 60) {
            atJan.rooms.contains { $0.isDirect && $0.membership == .invited }
        }
        let talk = atJan.rooms.first { $0.isDirect && $0.membership == .invited }!.id
        try await jan.client.joinRoom(roomId: talk)
        let looking = try await jan.client.openTimeline(roomId: talk, listener: Unheard())
        try await eventually("the request at Jan", seconds: 60) {
            if case .requested = jan.verification { return true }
            return false
        }
        try await jan.client.acceptVerification()

        // Both see the same emoji, and say so.
        XCTAssertTrue(element("verification-compare").waitForExistence(timeout: 60), "the emoji")
        try await eventually("the emoji at Jan") {
            if case .comparing = jan.verification { return true }
            return false
        }
        guard case let .comparing(theirs, _) = jan.verification else { return XCTFail("no emoji") }
        let shown = app.descendants(matching: .any).matching(identifier: "emoji").allElementsBoundByIndex.map(\.label)
        XCTAssertEqual(shown.count, theirs.count, "as many emoji as Jan has: \(shown)")
        for (one, label) in zip(theirs, shown) {
            XCTAssertTrue(label.contains(one.description), "\(label) is not \(one.description)")
        }
        // Four, and three under them.
        let tops = app.descendants(matching: .any).matching(identifier: "emoji").allElementsBoundByIndex.map(\.frame.minY)
        XCTAssertEqual(tops.map { abs($0 - tops[0]) < 1 }, [true, true, true, true, false, false, false], "\(tops)")
        shot("person-emoji")
        element("verification-match").tap()
        XCTAssertTrue(showing("Waiting for jan\(run) to confirm").waitForExistence(timeout: 30), "the wait for Jan")
        XCTAssertTrue(app.buttons["Cancel"].exists, "and the way out of it")
        try await jan.client.confirmVerification()
        XCTAssertTrue(element("verification-done").waitForExistence(timeout: 60), "the outcome")
        XCTAssertTrue(showing("Done: you and jan\(run) have verified each other.").exists, "naming Jan")
        element("verification-continue").tap()

        // Jan's page again, which says she is verified, and offers it no more.
        XCTAssertTrue(element("verification-done").waitForNonExistence(timeout: 30), "the comparing put away")
        let mark = element("person-verified")
        XCTAssertTrue(mark.waitForExistence(timeout: 60), "Jan, verified, in a mark")
        XCTAssertEqual(mark.label, "Verified")
        XCTAssertFalse(element("person-verify").exists, "nothing left to verify")
        shot("person-verified")
        _ = looking
        watching.cancel()
    }
}

/// A conversation a peer in a test has open without reading it.
private final class Unheard: TimelineListener, @unchecked Sendable {
    func onUpdate(items: [TimelineItem]) {}
}
