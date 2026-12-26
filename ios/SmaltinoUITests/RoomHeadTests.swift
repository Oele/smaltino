import XCTest

/// The head of a room's info, as Element X has it: round buttons under the room's name (Mute
/// or Unmute, the room's call, Invite, Share), editing and the link in the bar; and in a
/// conversation of two, inviting a third and verifying the other person from there.
final class RoomHeadTests: RoomTest {
    private let heads = ["head-mute", "head-unmute", "head-call", "invite", "head-share"]

    /// The round buttons shown now, from the start of the line.
    private func shownHeads() -> [String] {
        heads.filter { element($0).exists }.sorted { element($0).frame.minX < element($1).frame.minX }
    }

    /// Accepts the one invitation in the list, whatever it is called (a conversation of two is
    /// called by who asked).
    private func acceptTheInvitation() {
        expandSection("Invites")
        let accept = app.buttons.matching(NSPredicate(format: "identifier BEGINSWITH 'accept '")).firstMatch
        XCTAssertTrue(accept.waitForExistence(timeout: 60), "the invitation")
        touch(accept, until: element("composer"), "the conversation")
    }

    /// Name the conversation explicitly so a call to a newly created room
    /// would have a different name. The API device has no call media.
    private func openDirectConversation(large: Bool) async throws -> (Someone, String) {
        let lab = try Lab()
        let run = Lab.run
        let me = "ida\(run)"
        let mine = try await lab.register(me, "ida-secret-1", signedIn: true)
        let jon = try await lab.register("jon\(run)", "jon-secret-1", signedIn: true)
        let room = try await jon.createRoomForCalls(named: "Blue kiln", invite: [mine.userId])
        try await mine.join(room)
        try await mine.setAccountData("m.direct", [jon.userId: [room]])
        try await jon.setState("m.room.encryption", ["algorithm": "m.megolm.v1.aes-sha2"], in: room)
        app.launchArguments += ["--no-microphone"]
        if large { app.launchArguments += ["-UIPreferredContentSizeCategoryName", "UICTContentSizeCategoryAccessibilityXXXL"] }
        signIn(lab, me, "ida-secret-1")
        touch(app.buttons["room Blue kiln"], until: element("composer"), "the open direct conversation")
        return (jon, room)
    }

    /// The bar starts a voice call, the info a video call, both in the conversation that is
    /// open; one that is on is joined instead, and with a third invited it is the room's call.
    /// The same test also sees why a call ends on a server with no call server.
    func testDirectCallsStayInTheirConversation() async throws {
        let (jon, room) = try await openDirectConversation(large: false)
        let voice = element("call-voice"), video = element("call-video")
        let title = app.buttons["room-title"]
        XCTAssertTrue(voice.waitForExistence(timeout: 60))
        XCTAssertEqual(voice.label, "Voice call")
        XCTAssertEqual(video.label, "Video call")
        XCTAssertFalse(element("call-start").exists)
        still(voice)
        XCTAssertTrue(voice.isHittable && video.isHittable)
        XCTAssertLessThanOrEqual(title.frame.maxX, voice.frame.minX + 1)
        XCTAssertLessThanOrEqual(voice.frame.maxX, video.frame.minX + 1)
        XCTAssertTrue(element("room-search").exists, "the search beside them")
        shot("dm-call-bar")

        let sfu = !(ProcessInfo.processInfo.environment["SMALTINO_SFU"] ?? "").isEmpty
        let screen = element("call-screen")
        let told = element("call-told")
        let camera = app.descendants(matching: .any)
            .matching(NSPredicate(format: "identifier == 'call-picture' AND label == 'Camera of You'")).firstMatch
        for filming in [false, true] {
            if filming {
                touch(title, until: element("head-video-call"), "the direct conversation's info")
                XCTAssertEqual(element("head-voice-call").label, "Voice call")
                XCTAssertEqual(element("head-video-call").label, "Video call")
                XCTAssertFalse(element("head-call").exists)
                shot("dm-call-info")
                element("head-video-call").tap()
            } else {
                voice.tap()
            }
            XCTAssertTrue(screen.waitForExistence(timeout: 60))
            XCTAssertEqual(element("call-name").label, "Blue kiln", "the original conversation")
            if sfu {
                try await eventually("the call connected", seconds: 60) {
                    told.exists && (told.value as? String ?? "").contains("connected")
                }
                if filming { XCTAssertTrue(camera.waitForExistence(timeout: 30)) }
                XCTAssertEqual(camera.exists, filming)
                XCTAssertEqual(element("call-camera").label, filming ? "Turn the camera off" : "Turn the camera on")
                shot(filming ? "dm-call-video" : "dm-call-voice")
            } else {
                try await eventually("the call service is unavailable") {
                    told.exists && told.label.hasPrefix("The call ended") && self.element("call-close").exists
                }
                XCTAssertFalse(camera.exists)
                if !filming { shot("dm-call-no-sfu") }
            }
            let leave = element(sfu ? "call-leave" : "call-close")
            still(leave)
            leave.tap()
            XCTAssertTrue(screen.waitForNonExistence(timeout: 30))
            if filming {
                XCTAssertTrue(element("head-video-call").waitForExistence(timeout: 60))
                back()
            }
            XCTAssertTrue(voice.waitForExistence(timeout: 60))
        }
        let invitations = try await jon.invitations()
        XCTAssertTrue(invitations.isEmpty, "no second conversation was created")

        // A live call replaces both choices, without needing any media service.
        try await jon.joinCall(in: room)
        let join = element("call-start")
        XCTAssertTrue(join.waitForExistence(timeout: 60))
        XCTAssertEqual(join.label, "Join the call")
        XCTAssertFalse(voice.exists || video.exists)
        XCTAssertTrue(element("call-join").waitForExistence(timeout: 30))
        shot("dm-call-join")
        touch(title, until: element("head-call"), "joining from the info")
        XCTAssertEqual(element("head-call").label, "Join")
        XCTAssertFalse(element("head-voice-call").exists || element("head-video-call").exists)
        try await jon.leaveCall(in: room)
        XCTAssertTrue(element("head-voice-call").waitForExistence(timeout: 60))

        // Somebody else is invited: a call would reach them too, and is the room's.
        let kai = try await jon.lab.register("kai\(Lab.run)", "kai-secret-1", signedIn: true)
        try await jon.invite(kai.userId, to: room)
        XCTAssertTrue(element("head-call").waitForExistence(timeout: 60), "a call of the room")
        XCTAssertEqual(element("head-call").label, "Call")
        XCTAssertFalse(element("head-voice-call").exists || element("head-video-call").exists)
    }

    func testDirectCallsInMoreAtLargeText() async throws {
        _ = try await openDirectConversation(large: true)
        let more = element("room-more")
        let voice = element("more-voice-call"), video = element("more-video-call")
        touch(more, until: voice, "direct calls in More")
        XCTAssertEqual(voice.label, "Voice call")
        XCTAssertEqual(video.label, "Video call")
        XCTAssertFalse(element("more-call").exists || element("call-voice").exists || element("call-video").exists)
        XCTAssertLessThan(voice.frame.midY, video.frame.midY)
        XCTAssertTrue(element("more-search").exists)
        shot("dm-call-more")
        touch(element("more-info"), until: element("head-voice-call"), "the same choices in the info")
        XCTAssertTrue(element("head-video-call").exists)
        XCTAssertFalse(element("head-call").exists)
    }

    func testTheHeadMutesCallsInvitesAndShares() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "ida\(run)"
        try await lab.register(me, "ida-secret-1")
        let mine = try await lab.login(me, "ida-secret-1")
        let jon = try await lab.register("jon\(run)", "jon-secret-1", signedIn: true)
        let room = "Glaze lab \(run)"
        // (Where she might not call, the call would end by itself, as she was about to leave it.)
        let roomId = try await jon.createRoom(named: room, invite: [mine.userId], anyoneInvites: true, anyoneCalls: true)
        try await jon.send("welcome", to: roomId)

        app.launchArguments += ["--no-microphone"]
        signIn(lab, me, "ida-secret-1")
        accept(room, saying: "welcome")
        XCTAssertEqual(element("call-start").label, "Start a call", "a room of two is still a room")
        XCTAssertFalse(element("call-voice").exists || element("call-video").exists)
        touch(app.buttons["room-title"], until: element("head-share"), "the room's info, with its head")
        XCTAssertTrue(element("invite").waitForExistence(timeout: 30), "inviting, as anyone may here")
        XCTAssertEqual(shownHeads(), ["head-mute", "head-call", "invite", "head-share"], "the head's buttons, in Element X's order")
        // On one line, under the name.
        let middles = Set(["head-mute", "head-call", "invite", "head-share"].map { Int(element($0).frame.midY.rounded()) })
        XCTAssertEqual(middles.count, 1, "one line: \(middles)")
        XCTAssertLessThan(element("room-name").frame.maxY, element("head-mute").frame.minY, "under the name")
        XCTAssertEqual(element("head-mute").label, "Mute")
        XCTAssertEqual(element("head-call").label, "Call")
        XCTAssertEqual(element("invite").label, "Invite")
        XCTAssertEqual(element("head-share").label, "Share")
        // The link, in the bar. (Editing too, for who runs the room: not ida.)
        XCTAssertTrue(app.navigationBars.buttons["copy-link"].exists, "the link, in the bar")
        XCTAssertFalse(element("edit-room").exists, "no editing for a member")
        shot("room-head")

        // Jon keeps calls to the moderators: none is offered any more, and it says why. Then
        // everybody may again.
        let levels = try await jon.state("m.room.power_levels", in: roomId) ?? [:]
        var kept = levels
        kept["events"] = (levels["events"] as? [String: Any] ?? [:]).merging(["org.matrix.msc3401.call.member": 50]) { $1 }
        try await jon.setState("m.room.power_levels", kept, in: roomId)
        XCTAssertTrue(element("no-call").waitForExistence(timeout: 30), "why there is no call")
        XCTAssertEqual(element("no-call").label, "You don’t have permission to start a call in this room.")
        XCTAssertEqual(shownHeads(), ["head-mute", "invite", "head-share"], "no call in the head")
        shot("room-head-no-call")
        try await jon.setState("m.room.power_levels", levels, in: roomId)
        XCTAssertTrue(element("head-call").waitForExistence(timeout: 30), "the call offered again")
        XCTAssertFalse(element("no-call").exists)

        // Muted from the head: the choice under it follows, and the server keeps it; the
        // button becomes Unmute.
        element("head-mute").tap()
        XCTAssertTrue(element("head-unmute").waitForExistence(timeout: 30), "Unmute, in the head")
        XCTAssertEqual(element("head-unmute").label, "Unmute")
        try await eventually("the room muted, at the server") { await mine.pushRule("override", roomId) != nil }
        reach(element("hear-mute"), "the notification choices")
        chosen(element("hear-mute"), "muted, in the choice under it")
        app.swipeDown()
        // Unmuted: as the account has a room of its kind, every message; no rule of its own.
        element("head-unmute").tap()
        XCTAssertTrue(element("head-mute").waitForExistence(timeout: 30), "Mute again, in the head")
        try await eventually("the room unmuted, at the server") { await mine.pushRule("override", roomId) == nil }
        reach(element("hear-mute"), "the notification choices again")
        chosen(element("hear-default"), "every message heard again through the account's default")
        XCTAssertEqual(element("hear-default").label, "Default (All messages)")
        // Muted from the choice: the head follows.
        element("hear-mute").tap()
        chosen(element("hear-mute"), "muted, from the choice")
        app.swipeDown()
        XCTAssertTrue(element("head-unmute").waitForExistence(timeout: 30), "Unmute, in the head, after the choice")
        element("head-unmute").tap()
        XCTAssertTrue(element("head-mute").waitForExistence(timeout: 30), "Mute, in the head")

        // Shared through the system's sheet.
        element("head-share").tap()
        let sheet = app.otherElements["ActivityListView"]
        XCTAssertTrue(sheet.waitForExistence(timeout: 30), "the system's sheet for sharing")
        shot("room-head-share")
        // (A popover by the button since iOS 26, put away by a touch beside it; a sheet before,
        // with a button to close it.)
        let close = app.buttons["Close"]
        if close.exists && close.isHittable {
            close.tap()
        } else {
            app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.1)).tap()
        }
        XCTAssertTrue(sheet.waitForNonExistence(timeout: 30), "the sheet put away")
        // The link copied, from the bar.
        app.navigationBars.buttons["copy-link"].tap()
        XCTAssertTrue(showing("Link copied.").waitForExistence(timeout: 30), "word that the link was copied")
        // Invite leads to the invitation.
        element("invite").tap()
        XCTAssertTrue(element("people").waitForExistence(timeout: 30), "the field for whom to invite")
        app.swipeDown(velocity: .fast)
        XCTAssertTrue(element("head-call").waitForExistence(timeout: 30), "the info again")

        // The call, begun from here as from the conversation: its own screen, over everything.
        guard let port = ProcessInfo.processInfo.environment["SMALTINO_SFU"], !port.isEmpty else { return }
        element("head-call").tap()
        let screen = element("call-screen")
        try await eventually("the call's own screen", seconds: 30) { screen.exists }
        // In it, or told why not (an SFU not reached ends it at once): left, or put away.
        let out = element("call-leave")
        let ended = element("call-close")
        try await eventually("the way out of the call", seconds: 30) { out.exists || ended.exists }
        shot("room-head-call")
        if out.exists {
            still(out)
            out.tap()
        } else {
            ended.tap()
        }
        try await eventually("the call's screen gone", seconds: 30) { !screen.exists }
    }

    /// A conversation of two invites a third from its info, as a room does.
    func testAThirdIsInvitedFromAConversationOfTwo() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "ida\(run)"
        let mine = try await lab.register(me, "ida-secret-1")
        try await lab.register("jon\(run)", "jon-secret-1")
        let kim = try await lab.register("kim\(run)", "kim-secret-1", signedIn: true)
        let jon = try await Peer.signIn(lab, "jon\(run)", "jon-secret-1")
        let talk = try await jon.client.startDirectChat(userId: mine.userId)

        signIn(lab, me, "ida-secret-1")
        acceptTheInvitation()
        touch(app.buttons["room-title"], until: element("direct-person"), "the conversation's info, about jon")
        let invite = element("invite")
        XCTAssertTrue(invite.waitForExistence(timeout: 30), "inviting, in a conversation of two")
        invite.tap()
        write(kim.userId, in: "people")
        touch(found("kim\(run)"), until: showing("Invited kim\(run)."), "word that kim was invited")
        try await eventually("the invitation, at kim") { try await kim.invitations().contains(talk) }
    }

    /// The other person of a conversation of two is verified from its info, as from Element X's
    /// profile: a row under the one about them while they are not; the emoji compared over
    /// the info, as from their page; afterwards "Verified" under the name, and no row.
    func testTheOtherPersonIsVerifiedFromAConversationOfTwo() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "ida\(run)"
        let mine = try await lab.register(me, "ida-secret-1")
        try await lab.register("jan\(run)", "jan-secret-1")
        let jan = try await Peer.signIn(lab, "jan\(run)", "jan-secret-1")
        try await eventually("Jan's device to vouch for itself", seconds: 60) { jan.security?.device == .verified }
        let talk = try await jan.client.startDirectChat(userId: mine.userId)
        let looking = try await jan.client.openTimeline(roomId: talk, listener: NotRead())

        signIn(lab, me, "ida-secret-1")
        XCTAssertTrue(element("notice Set up recovery").waitForExistence(timeout: 60), "this device vouching for itself")
        acceptTheInvitation()
        touch(app.buttons["room-title"], until: element("direct-person"), "the conversation's info, about jan")
        let verify = element("verify-direct")
        XCTAssertTrue(verify.waitForExistence(timeout: 60), "the way to verify jan")
        XCTAssertEqual(verify.label, "Verify jan\(run)")
        XCTAssertFalse(element("mark-verified").exists, "not verified yet, under the name")
        XCTAssertGreaterThanOrEqual(verify.frame.minY, element("direct-person").frame.maxY - 1, "under the row about him")
        shot("direct-verify")
        verify.tap()
        XCTAssertTrue(showing("Waiting for jan\(run) to accept").waitForExistence(timeout: 60), "word that jan is asked")
        try await eventually("the request at jan", seconds: 60) {
            if case .requested = jan.verification { return true }
            return false
        }
        try await jan.client.acceptVerification()
        XCTAssertTrue(element("verification-compare").waitForExistence(timeout: 60), "the emoji")
        try await eventually("the emoji at jan") {
            if case .comparing = jan.verification { return true }
            return false
        }
        element("verification-match").tap()
        try await jan.client.confirmVerification()
        XCTAssertTrue(element("verification-done").waitForExistence(timeout: 60), "the outcome")
        element("verification-continue").tap()
        XCTAssertTrue(element("verification-done").waitForNonExistence(timeout: 30), "the comparing put away")

        // The info again: jan verified under the name and in the row about him; nothing to ask.
        XCTAssertTrue(element("mark-verified").waitForExistence(timeout: 60), "Verified, under the name")
        let about = element("direct-person")
        let verified = expectation(for: NSPredicate(format: "label CONTAINS 'Verified'"), evaluatedWith: about)
        XCTAssertEqual(XCTWaiter().wait(for: [verified], timeout: 60), .completed, "Verified, in the row about him: \(about.label)")
        XCTAssertFalse(verify.exists, "nothing left to ask")
        shot("direct-verified")

        // A check beside his name in the bar.
        back()
        let title = app.buttons["room-title"]
        let checked = expectation(for: NSPredicate(format: "label CONTAINS 'Verified'"), evaluatedWith: title)
        XCTAssertEqual(XCTWaiter().wait(for: [checked], timeout: 30), .completed, "a check in the bar: \(title.label)")
        shot("verified-in-the-bar")

        // He starts over with a new identity: what is said of that in the box's place offers to
        // verify him again, and goes with it.
        if case .password = try await jan.client.resetIdentity() {
            try await jan.client.confirmIdentityReset(password: "jan-secret-1")
        }
        XCTAssertTrue(element("identity-notice").waitForExistence(timeout: 60), "the notice in the box's place")
        XCTAssertTrue(element("composer").waitForNonExistence(timeout: 30), "no box to write in until then")
        // Said in the info too, whose row asks to verify him again, and on the page about him.
        touch(title, until: element("people-row"), "the info")
        XCTAssertTrue(element("mark-lost").waitForExistence(timeout: 30), "the changed identity, under the name")
        XCTAssertEqual(element("mark-lost").label, "Identity changed")
        XCTAssertFalse(element("mark-verified").exists, "verified no more")
        XCTAssertTrue(verify.waitForExistence(timeout: 30), "the row to verify him again")
        XCTAssertTrue(verify.label.contains("Verify again"), verify.label)
        shot("identity-changed-info")
        touch(element("direct-person"), until: element("person-name"), "the page about him")
        XCTAssertTrue(element("person-lost").waitForExistence(timeout: 30), "the changed identity, on the page about him")
        shot("identity-changed-person")
        back()
        XCTAssertTrue(element("people-row").waitForExistence(timeout: 30), "the info again")
        back()
        XCTAssertTrue(app.buttons["identity-verify"].waitForExistence(timeout: 30), "the notice again")
        app.buttons["identity-verify"].tap()
        XCTAssertTrue(showing("Waiting for jan\(run) to accept").waitForExistence(timeout: 60), "word that jan is asked again")
        try await eventually("the second request at jan", seconds: 60) {
            if case .requested = jan.verification { return true }
            return false
        }
        try await jan.client.acceptVerification()
        XCTAssertTrue(element("verification-compare").waitForExistence(timeout: 60), "the emoji, again")
        try await eventually("the emoji at jan, again") {
            if case .comparing = jan.verification { return true }
            return false
        }
        element("verification-match").tap()
        try await jan.client.confirmVerification()
        XCTAssertTrue(element("verification-done").waitForExistence(timeout: 60), "the outcome, again")
        element("verification-continue").tap()
        XCTAssertTrue(element("identity-notice").waitForNonExistence(timeout: 60), "the notice gone")
        XCTAssertTrue(element("composer").waitForExistence(timeout: 30), "the box again")
        _ = looking
    }

    /// Who asks to verify is answered from the conversation that is open, where the list, and what
    /// it says over itself, is out of sight; afterwards that conversation shows again, with a line
    /// that says who asked.
    func testWhoAsksToVerifyIsAnsweredFromTheConversation() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "ida\(run)"
        let mine = try await lab.register(me, "ida-secret-1")
        try await lab.register("jan\(run)", "jan-secret-1")
        let jan = try await Peer.signIn(lab, "jan\(run)", "jan-secret-1")
        try await eventually("Jan's device to vouch for itself", seconds: 60) { jan.security?.device == .verified }
        _ = try await jan.client.startDirectChat(userId: mine.userId)

        signIn(lab, me, "ida-secret-1")
        XCTAssertTrue(element("notice Set up recovery").waitForExistence(timeout: 60), "this device vouching for itself")
        acceptTheInvitation()
        XCTAssertTrue(element("composer").waitForExistence(timeout: 30), "the conversation")

        try await jan.client.requestVerificationOfPerson(userId: mine.userId)
        let respond = element("notice Respond")
        XCTAssertTrue(respond.waitForExistence(timeout: 60), "word over the conversation that jan asks")
        XCTAssertTrue(showing("jan\(run) asks to verify with you.").exists, "naming jan")
        XCTAssertTrue(element("composer").exists, "the conversation, not the list")
        shot("verify-asked-in-conversation")
        tap(respond, until: element("verification-accept"), "the request")
        element("verification-accept").tap()
        XCTAssertTrue(element("verification-compare").waitForExistence(timeout: 60), "the emoji")
        try await eventually("the emoji at jan") {
            if case .comparing = jan.verification { return true }
            return false
        }
        element("verification-match").tap()
        try await jan.client.confirmVerification()
        XCTAssertTrue(element("verification-done").waitForExistence(timeout: 60), "the outcome")
        element("verification-continue").tap()
        XCTAssertTrue(app.buttons["security-close"].waitForNonExistence(timeout: 30), "the security screen, gone by itself")
        XCTAssertTrue(element("composer").exists, "the conversation again")
        XCTAssertTrue(showing("jan\(run) asked to verify").waitForExistence(timeout: 30), "the line that says who asked")
        XCTAssertFalse(showing("Unsupported message").exists, "no unsupported message")
        shot("verify-line-in-conversation")
    }

    /// The room's own emoji and stickers (MSC2545), from its info: a row with how many packs,
    /// only where it holds any; behind it each pack under its name, how many pictures and whom
    /// they are owed to, the switch that takes it along, and its pictures with their names.
    func testTheRoomsEmojiAndStickersFromItsInfo() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "ida\(run)"
        try await lab.register(me, "ida-secret-1")
        let mine = try await lab.login(me, "ida-secret-1")
        let jon = try await lab.register("jon\(run)", "jon-secret-1", signedIn: true)
        let room = "Glaze packs \(run)"
        let roomId = try await jon.createRoom(named: room, invite: [mine.userId])
        try await jon.send("welcome", to: roomId)
        let picture = try await jon.uploadMedia(pngOf(.systemOrange, width: 96, height: 96), mime: "image/png", named: "cone.png")
        let info: [String: Any] = ["mimetype": "image/png", "w": 96, "h": 96]
        try await jon.setState("m.room.image_pack", [
            "pack": ["display_name": "Kiln faces", "attribution": "Drawn by the club"],
            "images": ["blob_glaze": ["url": picture, "body": "a glaze blob", "info": info, "usage": ["emoticon"]],
                       "cone": ["url": picture, "body": "a cone", "info": info]],
        ], in: roomId)

        signIn(lab, me, "ida-secret-1")
        accept(room, saying: "welcome")
        touch(app.buttons["room-title"], until: element("threads-row"), "the room's info")
        let way = element("packs-row")
        XCTAssertTrue(way.waitForExistence(timeout: 30), "the way to the room's emoji and stickers")
        XCTAssertTrue(way.label.contains("Emoji and stickers"), way.label)
        XCTAssertTrue(way.label.contains("1"), "how many packs, before the chevron: \(way.label)")
        touch(way, until: element("room-pack"), "the room's packs")
        XCTAssertTrue(element("room-pack").label.contains("Kiln faces"), element("room-pack").label)
        XCTAssertTrue(element("room-pack").label.contains("2 pictures · Drawn by the club"), element("room-pack").label)
        let pictures = app.descendants(matching: .any).matching(identifier: "pack-picture")
        try await eventually("its two pictures") { pictures.count == 2 }
        XCTAssertEqual(Set(pictures.allElementsBoundByIndex.map(\.label)), ["a glaze blob", "a cone"])
        shot("room-packs")
        // Ida is a reader of Jon's pack. Saving it needs no permission to edit it.
        cancelPackSave("pack-save", shot: "room-pack-zip")
        // Taken along to every room, and back: the account keeps it.
        XCTAssertFalse(isOn(toggle("pack-everywhere")), "not taken along yet")
        flip("pack-everywhere")
        try await eventually("taken along, as the account has it") {
            let kept = await mine.accountData("m.image_pack.rooms")
            return (kept?["rooms"] as? [String: Any])?[roomId] != nil
        }
        flip("pack-everywhere")
        try await eventually("left again, as the account has it") {
            let kept = await mine.accountData("m.image_pack.rooms")
            return (kept?["rooms"] as? [String: Any])?[roomId] == nil
        }
        back()
        XCTAssertTrue(element("threads-row").waitForExistence(timeout: 30), "the info again")
    }

    /// MSC4268, as Element X shows it: an encrypted room whose members read all of its history
    /// says so under its name; one asked in later reads what was said before, and each such
    /// message is marked beside its time, by whom it was shared, which a touch says in full.
    func testSharedHistoryIsSaidOfTheRoomAndMarkedOnTheMessages() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "ida\(run)"
        let mine = try await lab.register(me, "ida-secret-1")
        try await lab.register("ann\(run)", "ann-secret-1")
        let ann = try await Peer.signIn(lab, "ann\(run)", "ann-secret-1")
        try await eventually("Ann's device to vouch for itself", seconds: 60) { ann.security?.device == .verified }
        try await ann.client.setDisplayName(name: "Ann Kiln")
        // Ida signs in first: the keys are handed to the devices she has when she is asked in.
        signIn(lab, me, "ida-secret-1")
        XCTAssertTrue(element("notice Set up recovery").waitForExistence(timeout: 60), "her device vouching for itself")
        let room = "Kiln log \(run)"
        let roomId = try await ann.client.createRoom(name: room, invite: [], encrypted: true, space: nil)
        let looking = try await ann.client.openTimeline(roomId: roomId, listener: NotRead())
        try await looking.sendText(text: "fired at cone 6")
        // (Sent before she is asked in: else the key would come to her as to any member.)
        let annAtServer = try await lab.login("ann\(run)", "ann-secret-1")
        try await eventually("the message with the server", seconds: 60) {
            try await annAtServer.events(in: roomId).contains { $0["type"] as? String == "m.room.encrypted" }
        }
        try await ann.client.invite(roomId: roomId, userId: mine.userId)
        acceptTheInvitation()
        // What was said before she came: read, and marked as shared by Ann.
        let said = message("fired at cone 6")
        XCTAssertTrue(said.waitForExistence(timeout: 60), "the message from before")
        let mark = element("shared-history")
        XCTAssertTrue(mark.waitForExistence(timeout: 60), "the mark of a shared message")
        let words = "Ann Kiln (\(ann.client.userId())) shared this message since you were not in the room when it was sent."
        XCTAssertEqual(mark.label, words)
        shot("shared-history")
        mark.tap()
        XCTAssertTrue(app.alerts["Shared history"].waitForExistence(timeout: 30), "who shared it, in full")
        app.alerts.buttons["OK"].tap()
        // The room's info says so under its name.
        touch(app.buttons["room-title"], until: element("mark-history"), "the room's info, with what it shares")
        XCTAssertEqual(element("mark-history").label, "New members see history")
        _ = looking
    }
}

/// A conversation a peer in a test has open without reading it.
private final class NotRead: TimelineListener, @unchecked Sendable {
    func onUpdate(items: [TimelineItem]) {}
}
