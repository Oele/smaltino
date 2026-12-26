import LiveKit
import XCTest

/// Calls: seeing that one is going on in a room and who is in it, and being in one.
final class CallTests: RoomTest {
    /// From the sender's page over a group, Ann calls Bob alone: they have no conversation yet,
    /// so she is told that one is made and he is invited to it, and nothing is made while she
    /// says no. From his page in the conversation of two she calls again, with video, and is
    /// asked nothing. On a server without an SFU the conversation is still made and the app
    /// explains why the call ended.
    func testAPersonIsCalledByVoiceAndThenByVideo() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "ann\(run)"
        let mine = try await lab.register(me, "ann-secret-1")
        let bob = try await lab.register("bob\(run)", "bob-secret-1", signedIn: true)
        let name = "Bob Potter"
        _ = try await lab.call("PUT", "/_matrix/client/v3/profile/\(bob.userId)/displayname", ["displayname": name], token: bob.token)
        let cas = try await lab.register("cas\(run)", "cas-secret-1", signedIn: true)
        let room = "Wheel \(run)"
        let group = try await bob.createRoomForCalls(named: room, invite: [mine.userId, cas.userId])
        try await cas.join(group)
        try await bob.send("ready for a call", to: group)
        let peer = try await Peer.signIn(lab, "bob\(run)", "bob-secret-1")
        let atBob = PeerRooms()
        let watching = peer.client.subscribeRooms(listener: atBob)
        defer { watching.cancel() }

        app.launchArguments += ["--no-microphone"]
        signIn(lab, me, "ann-secret-1")
        accept(room, saying: "ready for a call")
        touchSender(of: "ready for a call")
        let voice = element("person-voice-call")
        let video = element("person-video-call")
        XCTAssertTrue(voice.waitForExistence(timeout: 30), "a call to Bob")
        XCTAssertTrue(video.exists)
        try await says(element("person-name"), name, "Bob's profile")
        shot("person-calls")
        voice.tap()
        // Asked first; "Cancel" makes nothing.
        let question = app.alerts["Call \(name)?"]
        XCTAssertTrue(question.waitForExistence(timeout: 30), "what comes before the call")
        shot("person-call-new")
        question.buttons["Cancel"].tap()
        XCTAssertTrue(question.waitForNonExistence(timeout: 15))
        let none = try await bob.invitations()
        XCTAssertTrue(none.isEmpty, "a conversation made without a yes")
        try await eventually("his page, as it was") { voice.isEnabled }
        voice.tap()
        XCTAssertTrue(question.waitForExistence(timeout: 30), "asked again")
        question.buttons["Invite and call"].tap()

        let screen = element("call-screen")
        let sfu = !(ProcessInfo.processInfo.environment["SMALTINO_SFU"] ?? "").isEmpty
        func checkName() async throws {
            try await says(element("call-name"), name, "the person called")
            if sfu { try await says(element("call-calling"), "Calling \(name)…", "calling Bob") }
        }
        XCTAssertTrue(screen.waitForExistence(timeout: 60), "the voice call over the conversation")
        // Check the name while Bob is still only invited to the new conversation.
        try await checkName()
        try await eventually("Bob invited to a conversation of two", seconds: 60) {
            atBob.rooms.contains { $0.isDirect && $0.membership == .invited }
        }
        let talk = try XCTUnwrap(atBob.rooms.first { $0.isDirect && $0.membership == .invited }?.id)
        XCTAssertNotEqual(talk, group)
        try await peer.client.joinRoom(roomId: talk)
        try await eventually("the new conversation encrypted") {
            atBob.rooms.contains { $0.id == talk && $0.isEncrypted && $0.membership == .joined }
        }
        let members = try await bob.joined(in: talk)
        XCTAssertEqual(Set(members), [mine.userId, bob.userId])

        let told = element("call-told")
        let camera = picture("Camera of You")
        for filming in [false, true] {
            if filming {
                touch(app.buttons["room-title"], until: element("direct-person"), "the conversation's info")
                touch(element("direct-person"), until: video, "Bob's page again")
                try await says(element("person-name"), name, "Bob's direct profile")
                video.tap()
                XCTAssertTrue(screen.waitForExistence(timeout: 60), "the video call")
                try await checkName()
            }
            if sfu {
                try await eventually("the SFU reached", seconds: 60) { self.value(of: told).contains("connected") }
                try await eventually("Ann calling in the same private conversation", seconds: 60) {
                    atBob.rooms.first { $0.id == talk }?.inCall.contains { $0.userId == mine.userId } == true
                }
                if filming { XCTAssertTrue(camera.waitForExistence(timeout: 30), "the camera on at once") }
                XCTAssertEqual(camera.exists, filming)
                XCTAssertEqual(element("call-camera").label, filming ? "Turn the camera off" : "Turn the camera on")
                shot(filming ? "person-call-video" : "person-call-voice")
            } else {
                try await eventually("told why the call ended") {
                    told.exists && told.label.hasPrefix("The call ended") && self.element("call-close").exists
                }
                XCTAssertFalse(camera.exists, "no camera without a connection")
                if !filming { shot("person-call-no-sfu") }
            }
            XCTAssertTrue(atBob.rooms.first { $0.id == group }?.inCall.isEmpty == true, "no group call")
            let leave = element(sfu ? "call-leave" : "call-close")
            still(leave)
            leave.tap()
            try await eventually("the call over, back in the conversation or its info") {
                !screen.exists && !self.element("in-call-bar").exists
                    && (self.element("composer").exists || (filming && self.element("direct-person").exists))
                    && atBob.rooms.first { $0.id == talk }?.inCall.isEmpty == true
            }
        }
        let more = try await bob.invitations()
        XCTAssertTrue(more.isEmpty, "no second conversation")
        let events = try await cas.events(in: group)
        XCTAssertFalse(events.contains { $0["type"] as? String == callMember }, "no call in the group")
    }

    /// The state of a room says who is in its call. Two others, over the API alone, come
    /// into the call of a room and leave it, as call apps do: the room's row in the list
    /// is marked while anyone is in it, and a line over the conversation names them. The
    /// user's own part in a call, on another device, is said without a name.
    /// As Android's `aCallGoingOnShowsOnTheRoomAndInIt`, and a little more.
    func testACallGoingOnShowsOnTheRoomAndInIt() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "ann\(run)"
        let mine = try await lab.register(me, "ann-secret-1")
        let cas = try await lab.register("cas\(run)", "cas-secret-1", signedIn: true)
        let dov = try await lab.register("dov\(run)", "dov-secret-1", signedIn: true)
        let room = "Firing \(run)"
        let roomId = try await cas.createRoomForCalls(named: room, invite: [mine.userId, dov.userId])
        try await dov.join(roomId)
        try await cas.send("the kiln is on", to: roomId)

        signIn(lab, me, "ann-secret-1")
        accept(room, saying: "the kiln is on")
        let bar = element("call-bar")
        XCTAssertFalse(bar.exists, "no word of a call while there is none")

        // Cas comes into the room's call, and the conversation says so; Dov too, and it
        // names both, who came first first.
        try await cas.joinCall(in: roomId)
        try await says(bar, "cas\(run) is in a call here.", "who is in the call, over the conversation")
        try await dov.joinCall(in: roomId)
        try await says(bar, "cas\(run) and dov\(run) are in a call here.", "both of them, over the conversation")
        shot("call-in-conversation")

        // The room's row in the list is marked.
        let row = app.buttons["room \(room)"]
        try await backToTheList(row)
        try await eventually("the mark on the room in the list") { self.marked(row) }
        // (It stands beside what waits to be read there, not in its place.)
        try await cas.send("glaze next", to: roomId)
        try await eventually("the mark, and what is unread beside it") { self.marked(row) && row.label.contains("unread") }
        shot("call-in-list")

        // Both leave, and the mark goes; one comes back, and it is there again.
        try await cas.leaveCall(in: roomId)
        try await dov.leaveCall(in: roomId)
        try await eventually("the mark gone, with nobody in the call") { row.exists && !self.marked(row) }
        shot("call-over-in-list")
        try await dov.joinCall(in: roomId)
        try await eventually("the mark again, with a call begun again") { self.marked(row) }

        // In the conversation it is Dov alone now, and when he leaves the line goes.
        tap(row, until: bar, "the conversation, with word of the call")
        try await says(bar, "dov\(run) is in a call here.", "the one who is in the call now")
        try await dov.leaveCall(in: roomId)
        XCTAssertTrue(bar.waitForNonExistence(timeout: 30), "no word of a call once it is over")
        XCTAssertTrue(message("the kiln is on").exists, "the conversation, still there")
        shot("call-over-in-conversation")

        // The user's own part in a call can only be on another device: said so, and not by
        // name; and with someone else there, the line names the other alone.
        let elsewhere = try await lab.login(me, "ann-secret-1")
        try await elsewhere.joinCall(in: roomId)
        try await says(bar, "You are in a call here, on another device.", "the user's own part in a call")
        shot("call-of-ones-own")
        try await cas.joinCall(in: roomId)
        try await says(bar, "cas\(run) is in a call here.", "the other one in the call, the user aside")
        try await elsewhere.leaveCall(in: roomId)
        try await cas.leaveCall(in: roomId)
        XCTAssertTrue(bar.waitForNonExistence(timeout: 30), "no word of a call once that one is over too")
    }

    /// The word that someone started a call says how the call stands, as it goes on: while it
    /// is on, who started it, with the way into it beside it; once it is over, that it ended
    /// and how long it lasted; a ring nobody answered, missed. Before, it said for ever that
    /// someone started a call, and nothing that it had stopped.
    /// Cas's calls are made the way a call app keeps them, by an event in the room's state
    /// for his device, with no SFU: so on any homeserver. Ann's own, joined from the word, is
    /// a real one, which a homeserver without an SFU ends at once. As Android's
    /// `theWordOfACallSaysHowTheCallStands` and the web's.
    func testTheWordOfACallSaysHowTheCallStands() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "ann\(run)"
        let mine = try await lab.register(me, "ann-secret-1")
        let cas = try await lab.register("cas\(run)", "cas-secret-1", signedIn: true)
        let room = "Bell \(run)"
        let roomId = try await cas.createRoomForCalls(named: room, invite: [mine.userId])
        try await cas.send("ring the bell", to: roomId)

        app.launchArguments += ["--no-microphone"]
        signIn(lab, me, "ann-secret-1")
        accept(room, saying: "ring the bell")
        let join = element("call-item-join")
        let joins = app.descendants(matching: .any).matching(identifier: "call-item-join")

        // Cas's call, told of: on, with the way into it beside its word. Over once he has
        // left, and how long it lasted said; the way into it gone.
        try await cas.joinCall(in: roomId)
        try await cas.tellOfCall("notification", in: roomId)
        try await eventually("the call, on") { self.showing("cas\(run) started a call").exists }
        try await eventually("the way into it") { join.exists }
        XCTAssertEqual(join.label, "Join")
        shot("call-word-on")
        try await cas.leaveCall(in: roomId)
        try await eventually("the call, over, with how long it lasted") { self.showing("Call ended · ").exists }
        try await eventually("the way into it gone") { joins.count == 0 }
        // With when it was, as a message has; and nothing to call back.
        let over = showing("Call ended · ").label
        XCTAssertNotNil(over.range(of: "Call ended · [0-9:]+\\s+[0-9]{1,2}:[0-9]{2}", options: .regularExpression), "when it was: \(over)")
        let back = element("call-item-back")
        XCTAssertFalse(back.exists, "a call that was had, called back")

        // He rings, and gives up before ann answers: a missed call, with the way to call back.
        try await cas.joinCall(in: roomId)
        try await cas.tellOfCall("ring", in: roomId)
        try await eventually("the way into the ring") { joins.count == 1 }
        try await cas.leaveCall(in: roomId)
        try await eventually("the ring, missed") { self.showing("Missed call").exists }
        try await eventually("the way into it gone") { joins.count == 0 }
        try await eventually("the way to call back") { back.exists }
        XCTAssertEqual(back.label, "Call back")
        shot("call-word-over")

        // Once more, and ann goes in by the word: she is in the call with him (or told why
        // not, where the homeserver has no SFU). She leaves it again where she is in it, at
        // once: simply left, though her SFU may not be reached yet.
        try await cas.joinCall(in: roomId)
        try await cas.tellOfCall("notification", in: roomId)
        try await eventually("the way into the call") { joins.count == 1 }
        XCTAssertFalse(back.exists, "called back while a call goes on")
        join.tap()
        let told = element("call-told")
        let together = "In the call with cas\(run)."
        try await eventually("ann in the call with cas, or told why not") {
            told.exists && (told.label == together || told.label.hasPrefix("The call ended"))
        }
        if told.label == together {
            let out = element("call-leave")
            still(out)
            out.tap()
            try await eventually("the call's bar gone") { !self.element("in-call-bar").exists }
        }
        try await cas.leaveCall(in: roomId)
    }

    /// A call begun in the app and joined by someone else: each is told of the other, and
    /// each hears the other, which they only do if the keys for the sound reached them and
    /// what is sent is encrypted with the key the other has. The other is the app's own
    /// call code (ios/CallMedia), run here in the test with the core of a second device,
    /// as Android's `aCallIsBegunJoinedByAnotherAndLeft` has it. Neither has a microphone
    /// or a camera (the Mac has neither): a tone goes out in the microphone's place, and
    /// pictures made on the spot in the camera's. "Heard" is what LiveKit's library says of
    /// the others' sound: decrypted. The call has a screen of its own, as phones show one.
    func testACallIsBegunJoinedByAnotherAndLeft() async throws {
        try needsAnSfu()
        let lab = try Lab()
        let run = Lab.run
        let me = "ann\(run)"
        let mine = try await lab.register(me, "ann-secret-1")
        // A third room member stays out of the call. Leaving a group call keeps Bob in
        // it, whereas hanging up a ringing two-person call can end it at both devices.
        let cas = try await lab.register("cas\(run)", "cas-secret-1", signedIn: true)
        try await lab.register("bob\(run)", "bob-secret-1")
        let bob = try await Peer.signIn(lab, "bob\(run)", "bob-secret-1")
        let room = "Wheel \(run)"
        let roomId = try await bob.client.createRoom(name: room, invite: [mine.userId, cas.userId], encrypted: true, space: nil)
        try await cas.join(roomId)

        app.launchArguments += ["--no-microphone"]
        signIn(lab, me, "ann-secret-1")
        let start = element("call-start")
        expandSection("Invites")
        let accept = app.buttons["accept \(room)"]
        XCTAssertTrue(accept.waitForExistence(timeout: 60), "the invitation")
        tap(accept, until: start, "the conversation, with the way into a call")
        XCTAssertEqual(start.label, "Start a call")

        // Ann begins: in the call, alone, with the SFU reached. The call has the whole
        // screen, which says who is called.
        start.tap()
        let screen = element("call-screen")
        try await eventually("the call's own screen", seconds: 30) { screen.exists }
        let told = element("call-told")
        try await says(told, "You are in the call. Nobody else is yet.", "the call, with nobody else in it")
        try await eventually("the SFU reached") { self.value(of: told).contains("connected") }
        let calling = element("call-calling")
        try await says(calling, "Waiting for the others…", "waiting for the group")
        shot("call-calling")

        // Bob joins from the room after his device sees Ann's call there.
        let roomList = PeerRooms()
        let watching = bob.client.subscribeRooms(listener: roomList)
        defer { watching.cancel() }
        try await eventually("Ann's existing call in Bob's room list", seconds: 60) {
            roomList.rooms.first { $0.id == roomId }?.inCall.contains { $0.userId == mine.userId } == true
        }
        let atBob = CallSeen()
        let bobs = CallSession(client: bob.client, roomId: roomId, roomName: room, encrypted: true, standIn: true) { atBob.state = $0 }
        bobs.start()
        try await says(told, "In the call with bob\(run).", "the call, with bob in it")
        try await eventually("no longer calling", seconds: 30) { !calling.exists }
        try await atBob.eventually("ann in the call, at bob", seconds: 60, in: self) { atBob.state?.members.count == 2 && atBob.state?.connected == true }
        // Each hears the other: sound that came through and could be decrypted. For bob,
        // who came later, that is sound encrypted with the key ann made when he came.
        try await eventually("bob heard, at ann", seconds: 60) { self.value(of: told).contains("heard") }
        try await atBob.eventually("ann heard, at bob", seconds: 60, in: self) { atBob.state?.heard.isEmpty == false }
        shot("call")

        // The camera: hers is shown to herself, small in the corner, in the shape of what is
        // filmed (640 by 480 here), and it reaches bob.
        element("call-camera").tap()
        let hers = picture("Camera of You")
        try await eventually("her own camera, on screen", seconds: 30) { hers.exists }
        try await atBob.eventually("her camera, at bob", in: self) { atBob.state?.pictures.count == 1 }
        try await eventually("her picture small in the corner, in the shape of what is filmed") {
            let whole = screen.frame
            let picture = hers.frame
            let cornered = picture.midX > whole.midX && picture.midY > whole.midY && picture.width < whole.width / 2
            return cornered && picture.height > 0 && abs(picture.width / picture.height / (4.0 / 3) - 1) < 0.03
        }
        XCTAssertFalse(element("call-turn-camera").exists, "no other camera to turn to (the simulator has none)")
        // Bob's camera too: large on her screen, with his name.
        bobs.film(true)
        let his = picture("Camera of bob\(run)")
        try await eventually("his camera, on her screen", seconds: 30) { his.exists }
        try await eventually("his picture, large") { his.frame.width > screen.frame.width / 2 }
        shot("call-cameras")
        bobs.film(false)
        try await eventually("his camera, gone", seconds: 30) { !his.exists }
        element("call-camera").tap()
        try await eventually("her camera, off", seconds: 30) { !hers.exists }
        try await atBob.eventually("her camera gone, at bob", in: self) { atBob.state?.pictures.isEmpty == true }

        // The microphone can be kept silent and let be heard again.
        let microphone = element("call-microphone")
        microphone.tap()
        try await eventually("the microphone, silent") { microphone.label == "Unmute the microphone" }
        microphone.tap()
        try await eventually("the microphone, heard again") { microphone.label == "Mute the microphone" }
        // The loudspeaker, on and off: a phone has an earpiece besides it. (Where the sound
        // then goes, the simulator cannot show: it has neither.)
        let speaker = element("call-speaker")
        XCTAssertTrue(speaker.exists, "the loudspeaker's button, on a phone")
        let loud = speaker.label == "Turn the loudspeaker off"
        speaker.tap()
        try await eventually("the loudspeaker switched") { speaker.label == (loud ? "Turn the loudspeaker on" : "Turn the loudspeaker off") }
        speaker.tap()
        try await eventually("the loudspeaker as it was") { speaker.label == (loud ? "Turn the loudspeaker off" : "Turn the loudspeaker on") }

        // Back to the conversation: the call goes on in its bar there, which leads back.
        element("call-back").tap()
        try await eventually("the call's screen gone", seconds: 30) { !screen.exists }
        try await eventually("the conversation", seconds: 30) { element("composer").exists }
        try await says(told, "In the call with bob\(run).", "the call, in its bar over the conversation")
        shot("call-in-conversation-bar")
        element("call-show").tap()
        try await eventually("the call's screen again", seconds: 30) { screen.exists }
        element("call-back").tap()
        try await eventually("the call's screen gone again", seconds: 30) { !screen.exists }

        // Out of sight, the app stays in the call: its core goes on (its membership is
        // renewed every five seconds and ends after eight without), and so does the sound.
        XCUIDevice.shared.press(.home)
        try await Task.sleep(for: .seconds(15))
        XCTAssertEqual(atBob.state?.members.count, 2, "ann still in the call, at bob, with the app out of sight: \(atBob)")
        app.activate()
        try await says(told, "In the call with bob\(run).", "the call, with the app back")
        try await eventually("bob heard at ann, after the app came back") { self.value(of: told).contains("heard") }

        // Ann leaves: her bar is gone, bob is alone in the call, and she is told he is in one,
        // with the way into it. (Touched once the app stands in place again: see `still`.)
        let out = element("call-leave")
        still(out)
        out.tap()
        try await eventually("the call's bar gone", seconds: 30) { !element("in-call-bar").exists }
        try await atBob.eventually("bob alone in the call", in: self) { atBob.state?.members.count == 1 }
        let bar = app.descendants(matching: .any).matching(NSPredicate(
            format: "identifier == %@ AND label == %@", "call-bar", "bob\(run) is in a call here."
        )).firstMatch
        try await atBob.eventually("Bob still in the call and shown to Ann after she left", in: self) { bar.exists }
        XCTAssertTrue(element("call-join").exists, "the way into the call")
        shot("call-left")
        // Bob leaves: the call is over for everyone.
        bobs.leave()
        try await atBob.eventually("bob out of the call", in: self) { atBob.state?.over == true }
        try await eventually("no call any more", seconds: 30) { !element("call-bar").exists }
    }

    /// A call of three that the app comes into last, with the others' cameras on, and then
    /// adds to: her camera on, off and on again, and her screen; after which bob turns his
    /// camera off and on again and cas shows his screen. Each is a new offer to the SFU over
    /// a connection that already receives the others' sound and pictures. Each hears the
    /// others and sees what they show, decrypted, and nobody's connection is lost on the way.
    /// As the web's "people in a call". The others are the app's own call code (ios/CallMedia)
    /// with the cores of two more devices, run here in the test. (Over the single peer
    /// connection that LiveKit's Swift SDK has by default since 2.21.0, bob's camera, put on
    /// again, went out as H264 where musivum 7fe5f7d had it down as VP8, and ann never saw it
    /// again, two runs in two on 8 December 2026; with two connections, as the app has them
    /// (CallSession.connect), it passes.)
    func testAThirdComesIntoACallOfTwoAndAddsHerCameraAndScreen() async throws {
        try needsAnSfu()
        let lab = try Lab()
        let run = Lab.run
        let me = "trioann\(run)"
        let (bobName, casName) = ("triobob\(run)", "triocas\(run)")
        let mine = try await lab.register(me, "ann-secret-1")
        let bobAccount = try await lab.register(bobName, "bob-secret-1")
        let casAccount = try await lab.register(casName, "cas-secret-1", signedIn: true)
        let bob = try await Peer.signIn(lab, bobName, "bob-secret-1")
        let room = "Trio \(run)"
        let roomId = try await bob.client.createRoom(name: room, invite: [mine.userId, casAccount.userId], encrypted: true, space: nil)
        try await casAccount.join(roomId)
        let cas = try await Peer.signIn(lab, casName, "cas-secret-1")

        // What each of the two others has of the others: cameras, screens.
        func cameras(_ seen: CallSeen) -> Int { seen.state?.pictures.filter { $0.of != CallPicture.own && !$0.screen }.count ?? 0 }
        func screens(_ seen: CallSeen) -> Int { seen.state?.pictures.filter { $0.of != CallPicture.own && $0.screen }.count ?? 0 }

        // Bob begins the call, and cas joins it once his device sees it; both turn their
        // cameras on, and each hears and sees the other.
        let atBob = CallSeen()
        let bobs = CallSession(client: bob.client, roomId: roomId, roomName: room, encrypted: true, standIn: true) { atBob.state = $0 }
        bobs.start()
        try await atBob.eventually("bob in the call, his SFU reached", seconds: 60, in: self) { atBob.state?.connected == true }
        let casRooms = PeerRooms()
        let watching = cas.client.subscribeRooms(listener: casRooms)
        defer { watching.cancel() }
        try await eventually("bob's call in cas's room list", seconds: 60) {
            casRooms.rooms.first { $0.id == roomId }?.inCall.contains { $0.userId == bobAccount.userId } == true
        }
        let atCas = CallSeen()
        let cass = CallSession(client: cas.client, roomId: roomId, roomName: room, encrypted: true, standIn: true) { atCas.state = $0 }
        cass.start()
        try await atCas.eventually("bob in the call, at cas", seconds: 60, in: self) { atCas.state?.members.count == 2 && atCas.state?.connected == true }
        try await atBob.eventually("cas heard, at bob", seconds: 60, in: self) { atBob.state?.heard.count == 1 }
        try await atCas.eventually("bob heard, at cas", seconds: 60, in: self) { atCas.state?.heard.count == 1 }
        bobs.film(true)
        cass.film(true)
        try await atBob.eventually("cas's camera, at bob", seconds: 30, in: self) { cameras(atBob) == 1 }
        try await atCas.eventually("bob's camera, at cas", seconds: 30, in: self) { cameras(atCas) == 1 }

        // Ann comes into it from the conversation: in the call with both, both heard by her
        // and she by both, and both cameras on her screen, decrypted and drawn (the stand-in's
        // pictures are never dark; what cannot be decrypted is not drawn at all).
        app.launchArguments += ["--no-microphone"]
        signIn(lab, me, "ann-secret-1")
        expandSection("Invites")
        let accept = app.buttons["accept \(room)"]
        XCTAssertTrue(accept.waitForExistence(timeout: 60), "the invitation")
        let join = element("call-join")
        tap(accept, until: join, "the conversation, with the way into the call")
        join.tap()
        let screen = element("call-screen")
        try await eventually("the call's own screen", seconds: 30) { screen.exists }
        let told = element("call-told")
        try await eventually("the call, with both in it", seconds: 60) {
            told.exists && told.label.hasPrefix("In the call with ") && told.label.contains(bobName) && told.label.contains(casName)
        }
        try await eventually("the SFU reached, and the others heard", seconds: 60) {
            let said = self.value(of: told)
            return said.contains("connected") && said.contains("heard")
        }
        try await atBob.eventually("ann in the call and heard, at bob", seconds: 60, in: self) {
            atBob.state?.members.count == 3 && atBob.state?.heard.count == 2
        }
        try await atCas.eventually("ann in the call and heard, at cas", seconds: 60, in: self) {
            atCas.state?.members.count == 3 && atCas.state?.heard.count == 2
        }
        func drawn(_ label: String) async throws {
            let shown = picture(label)
            try await eventually("\(label), at ann", seconds: 30) { shown.exists }
            try await eventually("\(label), decrypted and drawn at ann", seconds: 30) {
                guard shown.exists else { return false }
                let middle = self.colour(at: CGPoint(x: shown.frame.midX, y: shown.frame.midY))
                return max(middle.red, middle.green, middle.blue) > 60
            }
        }
        try await drawn("Camera of \(bobName)")
        try await drawn("Camera of \(casName)")
        shot("call-of-three")

        // Her camera on, off and on again: at both others each time.
        let camera = element("call-camera")
        for on in [true, false, true] {
            camera.tap()
            try await eventually("her own camera \(on ? "on" : "off")", seconds: 30) { picture("Camera of You").exists == on }
            try await atBob.eventually("her camera \(on ? "on" : "off"), at bob", seconds: 30, in: self) { cameras(atBob) == (on ? 2 : 1) }
            try await atCas.eventually("her camera \(on ? "on" : "off"), at cas", seconds: 30, in: self) { cameras(atCas) == (on ? 2 : 1) }
        }

        // Her screen, as the broadcast extension begins one (ScreenSharingTests): at both.
        let played = BroadcastPlayed()
        let share = element("call-share-screen")
        BroadcastPlayed.tell(BroadcastPlayed.started)
        try await eventually("her screen shown", seconds: 30) { share.label == "Stop showing your screen" }
        try await atBob.eventually("her screen, at bob", seconds: 30, in: self) { screens(atBob) == 1 }
        try await atCas.eventually("her screen, at cas", seconds: 30, in: self) { screens(atCas) == 1 }

        // Bob's camera off and on again, and cas's screen: at ann, and at the other.
        bobs.film(false)
        try await eventually("bob's camera gone, at ann", seconds: 30) { !picture("Camera of \(bobName)").exists }
        try await atCas.eventually("bob's camera gone, at cas", seconds: 30, in: self) { cameras(atCas) == 1 }
        bobs.film(true)
        try await drawn("Camera of \(bobName)")
        try await atCas.eventually("bob's camera again, at cas", seconds: 30, in: self) { cameras(atCas) == 2 }
        cass.share(true)
        try await drawn("Screen of \(casName)")
        try await atBob.eventually("cas's screen, at bob", seconds: 30, in: self) { screens(atBob) == 2 }
        shot("call-of-three-with-screens")

        // In the end each still hears both others and sees all there is, and nobody's
        // connection was lost on the way.
        try await drawn("Camera of \(casName)")
        XCTAssertTrue(value(of: told).contains("heard"), "the others heard at ann: \(value(of: told))")
        XCTAssertFalse(told.label.contains("Reconnecting"), "ann's call: \(told.label)")
        try await atBob.eventually("all of it, at bob", seconds: 30, in: self) {
            atBob.state?.heard.count == 2 && cameras(atBob) == 2 && screens(atBob) == 2 && atBob.state?.problem == nil
        }
        try await atCas.eventually("all of it, at cas", seconds: 30, in: self) {
            atCas.state?.heard.count == 2 && cameras(atCas) == 2 && screens(atCas) == 1 && atCas.state?.problem == nil
        }

        // Her screen stopped from the call, and everyone leaves.
        share.tap()
        try await eventually("the extension asked to end the broadcast", seconds: 30) { played.stopsAsked == 1 }
        BroadcastPlayed.tell(BroadcastPlayed.stopped)
        try await atBob.eventually("her screen gone, at bob", seconds: 30, in: self) { screens(atBob) == 1 }
        let out = element("call-leave")
        still(out)
        out.tap()
        try await eventually("the call's bar gone", seconds: 30) { !element("in-call-bar").exists }
        cass.leave()
        bobs.leave()
        try await atBob.eventually("bob out of the call", in: self) { atBob.state?.over == true }
        try await atCas.eventually("cas out of the call", in: self) { atCas.state?.over == true }
    }

    /// A camera that comes through the SFU before the core has told whose it is: the core
    /// lets its list of who is in the call settle a moment, and a sync may come late, as from
    /// a homeserver that restarted. Until the core tells of them it is someone's camera; from
    /// then on it is theirs, by name. Here the app's syncs are held back at the lab proxy
    /// while bob, in a call already, shows his camera, and ann comes into the call (starting
    /// it, for all her core knows). As Android's and the web's test of the same.
    func testACameraThatComesBeforeTheCoreTellsOfItsMemberIsTheirsOnceItDoes() async throws {
        try needsAnSfu()
        guard let proxy = labProxy() else { throw XCTSkip("no lab proxy: run the tests through scripts/ios.sh test") }
        let lab = try Lab()
        let run = Lab.run
        let me = "picann\(run)"
        let mine = try await lab.register(me, "ann-secret-1")
        try await lab.register("picbob\(run)", "bob-secret-1")
        let bob = try await Peer.signIn(lab, "picbob\(run)", "bob-secret-1")
        let room = "Easel \(run)"
        let roomId = try await bob.client.createRoom(name: room, invite: [mine.userId], encrypted: true, space: nil)

        app.launchArguments += ["--no-microphone"]
        signIn(Lab(through: proxy), me, "ann-secret-1")
        let start = element("call-start")
        expandSection("Invites")
        let accept = app.buttons["accept \(room)"]
        XCTAssertTrue(accept.waitForExistence(timeout: 60), "the invitation")
        tap(accept, until: start, "the conversation, with the way into a call")

        // From here on the app's core hears nothing new: the proxy holds every answer to its
        // syncs, also one under way. The one sync that joining a call asks for by itself, of
        // the sticky events of the room (a GET of /v3/sync, which the call waits for), is
        // answered meanwhile, with nothing of the room. (The first rule that fits is applied.)
        let token = try await tokenThatJoined(roomId, at: proxy)
        var held: [Int] = []
        for rule: [String: Any] in [
            ["action": "answer", "token": token, "path": #"/v3/sync\?"#, "json": ["next_batch": "held"]],
            ["action": "hold", "token": token, "path": "/sync"],
        ] {
            let created = try await askProxy(proxy, "POST", "/_proxy/rules", rule) as? [String: Any]
            let id = try XCTUnwrap(created?["id"] as? Int, "the proxy's rule")
            held.append(id)
            addTeardownBlock { Self.removeRule(proxy, id) }
        }

        // Bob begins a call, and shows his camera.
        let atBob = CallSeen()
        let bobs = CallSession(client: bob.client, roomId: roomId, roomName: room, encrypted: true, standIn: true) { atBob.state = $0 }
        bobs.start()
        try await atBob.eventually("bob in the call, his SFU reached", seconds: 60, in: self) { atBob.state?.connected == true }
        bobs.film(true)
        try await atBob.eventually("bob's camera on", in: self) { atBob.state?.camera == true }

        // Ann, told of no call, starts one: she is in bob's. His camera reaches her through
        // the SFU before her core has told of him: someone's.
        start.tap()
        let someones = picture("Camera of Someone")
        try await eventually("his camera, someone's", seconds: 30) { someones.exists }
        let told = element("call-told")
        XCTAssertFalse(told.exists && told.label.contains("picbob"), "bob told of already: \(told.label)")

        // Her syncs let go: her core tells of bob, and the camera is his.
        for id in held { Self.removeRule(proxy, id) }
        try await says(told, "In the call with picbob\(run).", "the call, with bob in it")
        let his = picture("Camera of picbob\(run)")
        try await eventually("his camera, his", seconds: 30) { his.exists }
        XCTAssertFalse(someones.exists, "a camera of someone left")
        // And what he sends could be decrypted, once her core had his key.
        try await eventually("bob heard, at ann", seconds: 60) { self.value(of: told).contains("heard") }
        shot("call-camera-told-late")

        let out = element("call-leave")
        still(out)
        out.tap()
        bobs.leave()
        try await atBob.eventually("bob out of the call", in: self) { atBob.state?.over == true }
    }

    /// A homeserver that does not hear from someone in a call for a while ends their membership
    /// of it, though they talk on through the SFU. The other waits for them, and says so, rather
    /// than taking them to have left; the call goes on at both ends, and they are in it as before
    /// once their homeserver has them again. First bob's app is cut off, then ann's (her call's
    /// screen stays, and bob waits for her). Hanging up still ends the call at once. As
    /// Android's and the web's test of the same.
    func testACallOfTwoOutlastsEitherLosingTheirHomeserverForAWhile() async throws {
        try needsAnSfu()
        guard let proxy = labProxy() else { throw XCTSkip("no lab proxy: run the tests through scripts/ios.sh test") }
        let lab = try Lab()
        let run = Lab.run
        let me = "awayann\(run)"
        let mine = try await lab.register(me, "ann-secret-1")
        try await lab.register("awaybob\(run)", "bob-secret-1")
        let bob = try await Peer.signIn(Lab(through: proxy), "awaybob\(run)", "bob-secret-1")
        try await bob.client.setDisplayName(name: "Bob Lark")
        let roomId = try await bob.client.startDirectChat(userId: mine.userId)

        app.launchArguments += ["--no-microphone"]
        signIn(Lab(through: proxy), me, "ann-secret-1")
        let start = element("call-voice")
        expandSection("Invites")
        let accept = app.buttons.matching(NSPredicate(format: "identifier BEGINSWITH 'accept '")).firstMatch
        XCTAssertTrue(accept.waitForExistence(timeout: 60), "the invitation to talk")
        tap(accept, until: start, "the conversation")

        // Bob calls, and she answers.
        let atBob = CallSeen()
        let bobs = CallSession(client: bob.client, roomId: roomId, roomName: me, encrypted: true, standIn: true) { atBob.state = $0 }
        bobs.start()
        let ring = element("ring-answer")
        try await eventually("the ring", seconds: 60) { ring.exists }
        ring.tap()
        let told = element("call-told")
        try await says(told, "In the call with Bob Lark.", "in the call with bob")
        try await atBob.eventually("ann in the call, at bob", seconds: 60, in: self) { atBob.state?.members.count == 2 && atBob.state?.connected == true }
        try await eventually("bob heard, at ann", seconds: 60) { self.value(of: told).contains("heard") }

        // Nothing a session asks its homeserver arrives, until it is let go.
        func cutOff(_ token: String) async throws -> Int {
            let made = try await askProxy(proxy, "POST", "/_proxy/rules", ["action": "fail", "token": token]) as? [String: Any]
            let id = try XCTUnwrap(made?["id"] as? Int, "the proxy's rule")
            addTeardownBlock { Self.removeRule(proxy, id) }
            return id
        }
        func token(of session: String) throws -> String {
            let read = try JSONSerialization.jsonObject(with: Data(session.utf8)) as? [String: Any]
            return try XCTUnwrap(read?["access_token"] as? String, "bob's access token")
        }

        // Ann's homeserver hears nothing of her: her call goes on, and bob waits for her. (Hers
        // first: just back herself, her app takes some seconds longer to hear that he hung up.)
        let annsCut = try await cutOff(tokenThatJoined(roomId, at: proxy))
        try await atBob.eventually("ann waited for, at bob", seconds: 60, in: self) { atBob.state?.away.contains { $0.userId == mine.userId } == true }
        try await Task.sleep(for: .seconds(5))
        XCTAssertTrue(element("call-screen").exists, "ann's call goes on")
        XCTAssertEqual(atBob.state?.members.count, 2, "the call goes on for bob")
        Self.removeRule(proxy, annsCut)
        try await atBob.eventually("ann back in it, at bob", seconds: 60, in: self) { atBob.state?.away.isEmpty == true && atBob.state?.members.count == 2 }
        try await says(told, "In the call with Bob Lark.", "and bob at ann's")

        // Now bob's of him: she waits for him, in the call still.
        let bobsCut = try await cutOff(token(of: bob.client.session()))
        let waiting = element("call-waiting")
        try await eventually("waiting for bob", seconds: 60) { waiting.exists && waiting.label == "Waiting for Bob Lark…" }
        XCTAssertEqual(told.label, "Waiting for Bob Lark…", "the call's bar")
        shot("call-waiting")
        try await Task.sleep(for: .seconds(5))
        XCTAssertTrue(waiting.exists, "waiting for bob still")
        XCTAssertFalse(element("call-left").exists, "bob said to have left")
        XCTAssertTrue(value(of: told).contains("heard"), "bob heard still")
        Self.removeRule(proxy, bobsCut)
        try await says(told, "In the call with Bob Lark.", "bob back in it")
        XCTAssertFalse(atBob.saidLeft, "nobody said to have left, at bob")

        // He hangs up: that is the end of it for her too, at once.
        bobs.leave()
        let hungUp = Date()
        try await eventually("her call over too", seconds: 15) { !self.element("call-screen").exists && !self.element("in-call-bar").exists }
        print("her call was over \(Date().timeIntervalSince(hungUp)) s after he hung up")
        try await atBob.eventually("bob out of the call", in: self) { atBob.state?.over == true }
    }

    /// As released, a call whose SFU the homeserver offers on plain HTTP elsewhere is refused
    /// before it is joined, in plain words in the call's bar (the core's transport.rs, decided
    /// 22 December 2026 for servers and 23 December for calls): no membership goes out, and no
    /// token is asked for. A Debug build, as the tests run, takes plain HTTP from anywhere:
    /// `--https-only` has it take them as a Release build does. The lab proxy offers the SFU at
    /// the route Matrix specifies, under a name that never resolves (RFC 2606). As Android's
    /// and the web's test of the same.
    func testAsReleasedACallThroughAnSfuOnPlainHttpElsewhereIsRefusedInPlainWords() async throws {
        guard let proxy = labProxy() else { throw XCTSkip("no lab proxy: run the tests through scripts/ios.sh test") }
        let lab = try Lab()
        let run = Lab.run
        let me = "callplain\(run)"
        let mine = try await lab.register(me, "call-secret-1")
        let cas = try await lab.register("callcas\(run)", "cas-secret-1", signedIn: true)
        let room = "Kiln \(run)"
        let roomId = try await cas.createRoomForCalls(named: room, invite: [mine.userId])

        app.launchArguments += ["--no-microphone", "--https-only"]
        // (Through the proxy, on this device: taken as released too.)
        signIn(Lab(through: proxy), me, "call-secret-1")
        let start = element("call-start")
        expandSection("Invites")
        let accept = app.buttons["accept \(room)"]
        XCTAssertTrue(accept.waitForExistence(timeout: 60), "the invitation")
        tap(accept, until: start, "the conversation, with the way into a call")

        // The app's session is the one that joined this room through the proxy; the join's
        // answer names the room. Its homeserver offers the SFU elsewhere, on plain WebSocket.
        let joins = try await askProxy(proxy, "POST", "/_proxy/log", [
            "method": "POST", "path": #"/(?:rooms/[^/?]+/join|join/[^/?]+)(?:\?.*)?$"#,
            "response": #""room_id"\s*:\s*"# + NSRegularExpression.escapedPattern(for: "\"\(roomId)\""),
        ]) as? [[String: Any]]
        let tokens = Set((joins ?? []).compactMap { $0["token"] as? String }.filter { !$0.isEmpty })
        let token = try XCTUnwrap(tokens.count == 1 ? tokens.first : nil, "the app's session, which joined the room")
        let sfu: [String: Any] = ["type": "m.livekit", "url": "ws://smaltino-lab.invalid:7880/livekit/sfu"]
        let created = try await askProxy(proxy, "POST", "/_proxy/rules", [
            "action": "answer", "token": token, "path": "^/_matrix/client/v1/rtc/transports",
            "json": ["transports": [sfu]],
        ]) as? [String: Any]
        let id = try XCTUnwrap(created?["id"] as? Int, "the proxy's rule")
        addTeardownBlock { Self.removeRule(proxy, id) }

        start.tap()
        let told = element("call-told")
        try await says(told, "The call ended: Calls on this server don't use a secure connection", "the refusal")
        shot("call-plain-http-refused")
        let asked = try await askProxy(proxy, "POST", "/_proxy/log", [
            "token": token, "path": #"call\.member|rtc\.member|delayed_event|get_token|openid"#,
        ]) as? [[String: Any]]
        XCTAssertEqual(asked?.count, 0, "asked for the call: \(asked ?? [])")
    }

    /// As released, someone in a call whose SFU the app may not use (on plain HTTP elsewhere:
    /// the core's transport.rs) cannot be heard or seen, and the call's screen says so, by
    /// name, in plain words (the core's), rather than leave them out without a word (until 23
    /// December 2026). It says so no more once their membership names an SFU that may be used,
    /// and again when it names the other once more; and no more once they leave, while the
    /// call goes on. Others in it are not named. Ben's and Cy's memberships are put in the
    /// room's state as a call app keeps them, with no SFU behind them (Cy's names one on HTTPS,
    /// which the core asks nothing of: the lab server does not vouch for it); Ann's call is a
    /// real one, so only where the lab server has an SFU. `--https-only` has the Debug build
    /// take servers as a Release build does. As Android's and the web's test of the same.
    func testAsReleasedSomeoneOnAnSfuOnPlainHttpElsewhereIsSaidToBeUnheardByName() async throws {
        try needsAnSfu()
        let lab = try Lab()
        let run = Lab.run
        let me = "unheardann\(run)"
        let mine = try await lab.register(me, "ann-secret-1")
        let ben = try await lab.register("unheardben\(run)", "ben-secret-1", signedIn: true)
        let cy = try await lab.register("unheardcy\(run)", "cy-secret-1", signedIn: true)
        let room = "Kiln \(run)"
        let roomId = try await ben.createRoomForCalls(named: room, invite: [mine.userId, cy.userId])
        try await cy.join(roomId)
        // Under a name that never resolves (RFC 2606).
        let plain = "http://smaltino-lab.invalid:8080/livekit/jwt"
        let secure = "https://sfu.example/livekit/jwt"

        app.launchArguments += ["--no-microphone", "--https-only"]
        signIn(lab, me, "ann-secret-1")
        let start = element("call-start")
        expandSection("Invites")
        let accept = app.buttons["accept \(room)"]
        XCTAssertTrue(accept.waitForExistence(timeout: 60), "the invitation")
        tap(accept, until: start, "the conversation, with the way into a call")
        start.tap()
        let told = element("call-told")
        try await says(told, "You are in the call. Nobody else is yet.", "ann in the call")
        let said = element("call-unreachable")
        let unheard = "unheardben\(run) can't be heard or seen: their call server isn't secure."

        // Ben on an SFU on plain HTTP elsewhere, Cy on one on HTTPS: Ben is said to be unheard.
        try await ben.joinCall(in: roomId, through: plain)
        try await cy.joinCall(in: roomId, through: secure)
        try await says(said, unheard, "ben, said to be unheard")
        shot("call-member-not-secure")
        // On HTTPS: not any more; elsewhere on plain HTTP again: again.
        try await ben.joinCall(in: roomId, through: secure)
        try await eventually("not said any more, on HTTPS") { !said.exists }
        try await ben.joinCall(in: roomId, through: plain)
        try await says(said, unheard, "ben, said to be unheard again")
        // He leaves: not any more, and the call goes on, with Cy.
        try await ben.leaveCall(in: roomId)
        try await eventually("not said any more, gone") { !said.exists }
        try await says(told, "In the call with unheardcy\(run).", "the call, going on with cy")
        let out = element("call-leave")
        still(out)
        out.tap()
        try await cy.leaveCall(in: roomId)
    }

    /// In a call that goes on, a device of somebody the user had verified that comes in with
    /// another identity gets no key to our sound (the core's held.rs). The call's screen says so,
    /// by name, with the two ways to settle it that the notice in the conversation has. Verified
    /// again, over the call, he hears at once, and it is said no more. As Android's
    /// (CallsTest) and the web's test of the same, which withdraws the verification.
    func testSomeoneVerifiedWhoComesInWithAnotherIdentityIsSaidNotToHearUntilVerifiedAgain() async throws {
        try needsAnSfu()
        let lab = try Lab()
        let run = Lab.run
        let me = "ida\(run)"
        let mine = try await lab.register(me, "ida-secret-1")
        try await lab.register("jan\(run)", "jan-secret-1")
        let jan = try await Peer.signIn(lab, "jan\(run)", "jan-secret-1")
        try await eventually("jan's device to vouch for itself", seconds: 60) { jan.security?.device == .verified }
        let talk = try await jan.client.startDirectChat(userId: mine.userId)
        let looking = try await jan.client.openTimeline(roomId: talk, listener: CallTalkNotRead())

        app.launchArguments += ["--no-microphone"]
        signIn(lab, me, "ida-secret-1")
        XCTAssertTrue(element("notice Set up recovery").waitForExistence(timeout: 60), "this device vouching for itself")
        expandSection("Invites")
        let accept = app.buttons.matching(NSPredicate(format: "identifier BEGINSWITH 'accept '")).firstMatch
        XCTAssertTrue(accept.waitForExistence(timeout: 60), "the invitation")
        touch(accept, until: element("composer"), "the conversation")

        // The two compare emoji, once from the conversation's info and once from the call.
        func compare() async throws {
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
        }
        touch(app.buttons["room-title"], until: element("direct-person"), "the conversation's info, about jan")
        XCTAssertTrue(element("verify-direct").waitForExistence(timeout: 60), "the way to verify jan")
        element("verify-direct").tap()
        try await compare()
        back()

        // Ida calls; jan starts over, and then comes into the call.
        let voice = element("call-voice")
        XCTAssertTrue(voice.waitForExistence(timeout: 60), "the way to call him")
        still(voice)
        voice.tap()
        let told = element("call-told")
        try await eventually("the SFU reached", seconds: 60) { self.value(of: told).contains("connected") }
        if case .password = try await jan.client.resetIdentity() {
            try await jan.client.confirmIdentityReset(password: "jan-secret-1")
        }
        let unheard = element("call-unheard-words")
        XCTAssertFalse(unheard.exists, "nothing said yet")
        let atJan = CallSeen()
        let jans = CallSession(client: jan.client, roomId: talk, roomName: me, encrypted: true, standIn: true) { atJan.state = $0 }
        jans.start()
        try await says(unheard, "jan\(run) can't hear or see you: their identity changed.", "that jan hears nothing")
        try await eventually("jan heard, at ida", seconds: 60) { self.value(of: told).contains("heard") }
        let settle = app.buttons["call-identity-settle"], verify = app.buttons["call-identity-verify"]
        XCTAssertEqual(settle.label, "Withdraw verification")
        XCTAssertEqual(verify.label, "Verify again")
        shot("call-unheard")
        for way in [settle, verify] {
            XCTAssertTrue(way.isHittable, "\(way.label), in reach")
            XCTAssertGreaterThanOrEqual(way.frame.minY, unheard.frame.maxY - 1, "\(way.label), under the words")
        }
        XCTAssertEqual(atJan.state?.heard.isEmpty, true, "ida not heard, at jan")

        verify.tap()
        try await compare()
        XCTAssertTrue(element("call-screen").exists, "the call, as it was")
        try await atJan.eventually("ida heard, at jan", seconds: 30, in: self) { atJan.state?.heard.isEmpty == false }
        try await eventually("said no more") { !unheard.exists }
        element("call-leave").tap()
        jans.leave()
        _ = looking
    }

    /// A homeserver that offers no SFU (call server) to publish a call on, as the lab Synapse:
    /// the call ends at once, and its bar says why in plain words, in the app's language (the
    /// core's words.rs). In the words of the library beneath, "no LiveKit transport to publish
    /// on", until 23 December 2026. The lab proxy makes the lab server such a homeserver: its
    /// route lists no SFU, and its well-known names none, as the core's test of the same has it
    /// (faults.rs, SfuNamed::Nowhere). As Android's and the web's test of the same.
    func testACallAtAHomeserverWithoutACallServerEndsAtOnceInPlainWords() async throws {
        guard let proxy = labProxy() else { throw XCTSkip("no lab proxy: run the tests through scripts/ios.sh test") }
        let lab = try Lab()
        let run = Lab.run
        let me = "callnone\(run)"
        let mine = try await lab.register(me, "call-secret-1")
        let cas = try await lab.register("callnonecas\(run)", "cas-secret-1", signedIn: true)
        let room = "Kiln \(run)"
        let roomId = try await cas.createRoomForCalls(named: room, invite: [mine.userId])
        func rule(_ rule: [String: Any]) async throws {
            let created = try await askProxy(proxy, "POST", "/_proxy/rules", rule) as? [String: Any]
            let id = try XCTUnwrap(created?["id"] as? Int, "the proxy's rule")
            addTeardownBlock { Self.removeRule(proxy, id) }
        }
        // The well-known for everyone who signs in through the proxy, before the app does (a
        // client keeps what it said); it is only asked where the route lists no SFU.
        try await rule(["action": "strip", "path": #"^/\.well-known/matrix/client"#, "member": ["org.matrix.msc4143.rtc_foci"]])

        app.launchArguments += ["--no-microphone"]
        signIn(Lab(through: proxy), me, "call-secret-1")
        let start = element("call-start")
        expandSection("Invites")
        let accept = app.buttons["accept \(room)"]
        XCTAssertTrue(accept.waitForExistence(timeout: 60), "the invitation")
        tap(accept, until: start, "the conversation, with the way into a call")

        // The app's session is the one that joined this room through the proxy; the join's
        // answer names the room. Its homeserver's route lists no SFU.
        let joins = try await askProxy(proxy, "POST", "/_proxy/log", [
            "method": "POST", "path": #"/(?:rooms/[^/?]+/join|join/[^/?]+)(?:\?.*)?$"#,
            "response": #""room_id"\s*:\s*"# + NSRegularExpression.escapedPattern(for: "\"\(roomId)\""),
        ]) as? [[String: Any]]
        let tokens = Set((joins ?? []).compactMap { $0["token"] as? String }.filter { !$0.isEmpty })
        let token = try XCTUnwrap(tokens.count == 1 ? tokens.first : nil, "the app's session, which joined the room")
        try await rule(["action": "answer", "token": token, "path": "^/_matrix/client/v1/rtc/transports", "json": ["transports": [Any]()]])

        start.tap()
        let told = element("call-told")
        try await says(told, "The call ended: This homeserver has no call server, so calls can't be made here.", "why the call ended, in plain words")
        shot("call-no-call-server")
    }

    /// What a call's SFU may be reached at without TLS, as iOS's App Transport Security lets
    /// the app, through which LiveKit's library reaches an SFU (URLSession): the device itself,
    /// by each of its names, as the core takes such an SFU (transport.rs: `localhost`,
    /// `127.0.0.1`, `::1`), plain HTTP and a WebSocket alike; and nothing elsewhere. The app's
    /// Info.plist says nothing of App Transport Security, so a Release build is as this Debug
    /// one. Found so on 23 December 2026 (iOS 27.2): with nothing said, App Transport Security
    /// lets all three through, the IP addresses too, without NSAllowsLocalNetworking, and
    /// refuses a name elsewhere (-1022). The app asks a server of its own on the device
    /// (`--tell-loopback`, ToldForTests.swift). As Android's test of the same (CallsTest).
    func testAnSfuOnThisDeviceIsReachedWithoutTlsAndNoneElsewhere() async throws {
        app.launchArguments += ["--tell-loopback"]
        app.launch()
        let told = element("loopback-told")
        XCTAssertTrue(told.waitForExistence(timeout: 30), "what the app reached")
        try await eventually("what the app reached: \(told.label)") { told.label != "none" }
        print("loopback-told: \(told.label)")
        let said = Dictionary(told.label.components(separatedBy: "; ").compactMap { part -> (String, String)? in
            guard let at = part.firstIndex(of: "=") else { return nil }
            return (String(part[..<at]), String(part[part.index(after: at)...]))
        }, uniquingKeysWith: { first, _ in first })
        for name in ["localhost", "127.0.0.1", "::1"] {
            XCTAssertEqual(said["http-\(name)"], "204", "plain HTTP to \(name): \(told.label)")
            XCTAssertEqual(said["ws-\(name)"], "ws:ok", "a WebSocket to \(name): \(told.label)")
        }
        // Refused by App Transport Security (NSURLErrorAppTransportSecurityRequiresSecureConnection).
        XCTAssertEqual(said["http-elsewhere"], "error:-1022", "plain HTTP elsewhere: \(told.label)")
        XCTAssertEqual(said["ws-elsewhere"], "error:-1022", "a WebSocket elsewhere: \(told.label)")
    }

    /// Takes a rule of the lab proxy away again, and lets go of what it holds. (Waited for
    /// without the main actor: also in a teardown block, which XCTest runs on the main thread
    /// after a failed assertion, where waiting for the main actor waits for ever.)
    /// The access token of the app's session: the one that joined this room through the proxy
    /// (the join's answer names the room).
    private func tokenThatJoined(_ roomId: String, at proxy: String) async throws -> String {
        let joins = try await askProxy(proxy, "POST", "/_proxy/log", [
            "method": "POST", "path": #"/(?:rooms/[^/?]+/join|join/[^/?]+)(?:\?.*)?$"#,
            "response": #""room_id"\s*:\s*"# + NSRegularExpression.escapedPattern(for: "\"\(roomId)\""),
        ]) as? [[String: Any]]
        let tokens = Set((joins ?? []).compactMap { $0["token"] as? String }.filter { !$0.isEmpty })
        return try XCTUnwrap(tokens.count == 1 ? tokens.first : nil, "the app's session, which joined the room")
    }

    private nonisolated static func removeRule(_ proxy: String, _ id: Int) {
        var request = URLRequest(url: URL(string: proxy + "/_proxy/rules/\(id)")!)
        request.httpMethod = "DELETE"
        let done = DispatchSemaphore(value: 0)
        URLSession.shared.dataTask(with: request) { _, _, _ in done.signal() }.resume()
        _ = done.wait(timeout: .now() + 10)
    }

    /// The call's buttons are drawn, not written, as Android draws them; the way out too, a
    /// red circle with no text to wrap on narrow screens. On the call's own screen all of them round, alike and on it; in the bar over
    /// the conversation the way out round and on it.
    /// With the device's text large and the app's largest on top of it, in Dutch and in
    /// Spanish, whose words are longer.
    func testTheCallsButtonsAreRoundAndDrawnInLargeTextAndOtherLanguages() async throws {
        try needsAnSfu()
        let lab = try Lab()
        let run = Lab.run
        let me = "ann\(run)"
        let mine = try await lab.register(me, "ann-secret-1", signedIn: true)
        let cas = try await lab.register("cas\(run)", "cas-secret-1", signedIn: true)
        let room = "Kiln shed \(run)"
        let roomId = try await cas.createRoomForCalls(named: room, invite: [mine.userId])
        try await mine.join(roomId)
        try await cas.send("the shed is warm", to: roomId)

        app.launchArguments += ["--no-microphone", "-UIPreferredContentSizeCategoryName", "UICTContentSizeCategoryXXXL"]
        signIn(lab, me, "ann-secret-1")
        openSettings("appearance")
        let sizes = app.segmentedControls["text-size"]
        reach(sizes, "the sizes of text")
        sizes.buttons["Largest"].tap()
        closeAccount()

        // (At this size the bar over the conversation is one row, its buttons in "More"
        // (RoomBarButtons.swift): the way into a call there.)
        let more = app.buttons["room-more"]
        let start = app.buttons["more-call"]
        let screen = element("call-screen")
        let out = element("call-leave")
        for language in ["nl", "es"] {
            openSettings("language")
            reach(element("language-\(language)"), "the languages")
            element("language-\(language)").tap()
            closeAccount()
            tap(app.buttons["room \(room)"], until: more, "the conversation, with \"More\" in its bar")
            tap(more, until: start, "\"More\", with the way into a call")
            start.tap()
            try await eventually("the call's own screen", seconds: 30) { screen.exists && out.exists }
            // Each round, as large as the others, and on the screen.
            let microphone = element("call-microphone")
            let window = app.windows.firstMatch.frame
            let reactions = element("call-reactions")
            XCTAssertTrue(reactions.waitForExistence(timeout: 30), "in the call, with the way to a hand and the emoji")
            for id in ["call-microphone", "call-camera", "call-speaker", "call-share-screen", "call-reactions", "call-back", "call-leave"] {
                let button = element(id).frame
                XCTAssertEqual(button.width, button.height, accuracy: 1, "\(id), round: \(button)")
                XCTAssertEqual(button.height, microphone.frame.height, accuracy: 1, "\(id), as large as the others")
                XCTAssertTrue(button.minX >= window.minX && button.maxX <= window.maxX, "\(id), on the screen: \(button)")
            }
            shot("call-way-out-\(language)-largest")
            let hand = app.buttons["call-hand"]
            tap(reactions, until: hand, "the hand and the emoji")
            for one in [hand, app.buttons["call-react 👍"], app.buttons["call-react 👎"]] {
                XCTAssertTrue(one.isHittable && window.contains(one.frame), "on the screen: \(one.frame)")
            }
            shot("call-reactions-\(language)-largest")
            hand.tap()
            try await eventually("our hand over the call", seconds: 30) { self.element("call-gesture").exists }

            // In the bar over the conversation, where the others are bare drawings: a red
            // circle, smaller, on the screen.
            element("call-back").tap()
            try await eventually("the conversation, with the call's bar", seconds: 30) {
                !screen.exists && self.element("composer").exists && out.exists
            }
            shot("call-bar-way-out-\(language)-largest")
            // The bar of a colour of its own, the theme's secondary container (#FADEBC), as on
            // Android and the web: at its start, top to bottom, nothing of the messages under
            // it shows through. (It was a tint of the accent, and with text this large the
            // conversation's first lines stood in it.)
            let bar = element("in-call-bar").frame
            // (From the foot of the navigation bar, where the call's bar may reach up past it:
            // its ground goes on into the safe area over it, as SwiftUI's `background` of a
            // colour does; what is seen there is the navigation bar's, drawn over it.)
            let top = max(bar.minY, app.navigationBars.firstMatch.frame.maxY)
            XCTAssertGreaterThanOrEqual(bar.maxY - top, 44, "the bar, under the navigation bar: \(bar)")
            let seen = XCUIScreen.main.screenshot().image
            for y in stride(from: top + 2, through: bar.maxY - 2, by: 4) {
                let ground = colour(at: CGPoint(x: bar.minX + 6, y: y), in: seen)
                XCTAssertTrue(abs(ground.red - 0xFA) <= 4 && abs(ground.green - 0xDE) <= 4 && abs(ground.blue - 0xBC) <= 4,
                              "the bar's own ground at \(Int(y - top)) of \(Int(bar.maxY - top)): \(ground)")
            }
            // (Its circle is drawn 32 points large there, smaller than on the call's screen,
            // and touched over 44, as iOS asks of anything to be touched: its frame.)
            XCTAssertEqual(out.frame.width, out.frame.height, accuracy: 1, "the way out, round in the bar: \(out.frame)")
            XCTAssertEqual(out.frame.height, 44, accuracy: 1, "touched over 44 points in the bar: \(out.frame)")
            XCTAssertLessThanOrEqual(out.frame.maxX, window.maxX, "on the screen: \(out.frame)")
            out.tap()
            try await eventually("out of the call", seconds: 30) { !self.element("in-call-bar").exists }
            back()
        }
    }

    /// A picture of the call, by whose it is.
    private func picture(_ label: String) -> XCUIElement {
        app.descendants(matching: .any).matching(NSPredicate(format: "identifier == 'call-picture' AND label == %@", label)).firstMatch
    }

    /// Being rung: someone else starts a call in a conversation of two, and the app says so
    /// over whatever is on screen, with a ringtone (not heard here: the tests start the app
    /// with --mute). Declined, the ring is gone, and the one who called is told and out of
    /// the call; answered, the app is in the call, on its own screen; given up, the ring
    /// goes. As Android's `aRingIsDeclinedAndAnotherAnswered`. (The missed call that the
    /// third leaves is said in a notification: CallNotificationTests.)
    func testARingIsDeclinedAndAnotherAnswered() async throws {
        try needsAnSfu()
        let lab = try Lab()
        let run = Lab.run
        let me = "ann\(run)"
        let mine = try await lab.register(me, "ann-secret-1")
        try await lab.register("bob\(run)", "bob-secret-1")
        let bob = try await Peer.signIn(lab, "bob\(run)", "bob-secret-1")
        let room = "Wheel \(run)"
        let roomId = try await bob.client.createRoom(name: room, invite: [mine.userId], encrypted: true, space: nil)

        app.launchArguments += ["--no-microphone"]
        signIn(lab, me, "ann-secret-1")
        let start = element("call-start")
        expandSection("Invites")
        let accept = app.buttons["accept \(room)"]
        XCTAssertTrue(accept.waitForExistence(timeout: 60), "the invitation")
        tap(accept, until: start, "the conversation")

        // Bob calls: ann is rung, with who it is and where.
        let atBob = CallSeen()
        var bobs = CallSession(client: bob.client, roomId: roomId, roomName: room, encrypted: true, standIn: true) { atBob.state = $0 }
        bobs.start()
        let ring = element("ring")
        let ringTold = element("ring-told")
        try await says(ringTold, "bob\(run) is calling, in \(room)", "the ring")
        shot("ring")
        // Declined: gone, and she is in no call. He is told, and is out of his: there is
        // nobody left to wait for.
        element("ring-decline").tap()
        try await eventually("the ring gone") { !ring.exists }
        XCTAssertFalse(element("in-call-bar").exists, "in no call")
        try await atBob.eventually("bob told, and out of the call", seconds: 60, in: self) {
            if let state = atBob.state, state.over, case .declined(let userId, _) = state.problem { return userId == mine.userId }
            return false
        }
        try await eventually("no call any more") { !self.element("call-bar").exists }

        // He calls once more. Answered: the ring is gone and she is in the call with him,
        // on its own screen.
        bobs = CallSession(client: bob.client, roomId: roomId, roomName: room, encrypted: true, standIn: true) { atBob.state = $0 }
        bobs.start()
        try await says(ringTold, "bob\(run) is calling, in \(room)", "the second ring")
        element("ring-answer").tap()
        try await eventually("the ring gone, answered") { !ring.exists }
        try await eventually("the call's own screen", seconds: 30) { self.element("call-screen").exists }
        try await says(element("call-told"), "In the call with bob\(run).", "in the call with bob")
        try await atBob.eventually("ann in the call, at bob", seconds: 60, in: self) { atBob.state?.members.count == 2 }
        element("call-leave").tap()
        try await eventually("the call's bar gone") { !self.element("in-call-bar").exists }
        bobs.leave()
        try await atBob.eventually("bob out of the call again", in: self) { atBob.state?.over == true }

        // A third time he gives up before she answers: the ring goes by itself.
        bobs = CallSession(client: bob.client, roomId: roomId, roomName: room, encrypted: true, standIn: true) { atBob.state = $0 }
        bobs.start()
        try await says(ringTold, "bob\(run) is calling, in \(room)", "the third ring")
        bobs.leave()
        try await eventually("the ring gone, given up", seconds: 60) { !ring.exists }
        XCTAssertFalse(element("in-call-bar").exists, "in no call")
    }

    /// A raised hand and an emoji, both ways: ours by the button of the call's screen, Bob's at
    /// his end; a hand until it is lowered or its owner leaves, an emoji for a moment. As
    /// Android's `handsAndEmojiAreSeenByEverybodyInTheCall`.
    func testHandsAndEmojiAreSeenByEverybodyInTheCall() async throws {
        try needsAnSfu()
        let lab = try Lab()
        let run = Lab.run
        let me = "ann\(run)"
        let mine = try await lab.register(me, "ann-secret-1")
        try await lab.register("bob\(run)", "bob-secret-1")
        let bob = try await Peer.signIn(lab, "bob\(run)", "bob-secret-1")
        let room = "Applause \(run)"
        let roomId = try await bob.client.createRoom(name: room, invite: [mine.userId], encrypted: true, space: nil)

        app.launchArguments += ["--no-microphone"]
        signIn(lab, me, "ann-secret-1")
        let start = element("call-start")
        expandSection("Invites")
        let accept = app.buttons["accept \(room)"]
        XCTAssertTrue(accept.waitForExistence(timeout: 60), "the invitation")
        tap(accept, until: start, "the conversation")
        let reactions = app.buttons["call-reactions"]
        tap(start, until: element("call-screen"), "the call's own screen")
        let atBob = CallSeen()
        let bobs = CallSession(client: bob.client, roomId: roomId, roomName: room, encrypted: true, standIn: true) { atBob.state = $0 }
        bobs.start()
        defer { bobs.leave() }
        try await says(element("call-told"), "In the call with bob\(run).", "in the call with bob")
        try await atBob.eventually("both in the call, at bob", seconds: 60, in: self) { atBob.state?.members.count == 2 && atBob.state?.status == .joined }
        /// Whether each hand that is up at Bob is his own.
        func up() -> [Bool] { atBob.state?.hands.map { of in atBob.state?.members.first { $0.memberId == of }?.own == true } ?? [] }
        func seen(_ words: String) -> XCUIElement {
            app.descendants(matching: .any).matching(NSPredicate(format: "identifier == 'call-gesture' AND label == %@", words)).firstMatch
        }

        XCTAssertTrue(reactions.waitForExistence(timeout: 30), "the way to them")
        XCTAssertEqual(reactions.label, "Reactions")
        let hand = app.buttons["call-hand"]
        tap(reactions, until: hand, "the hand and the emoji")
        XCTAssertEqual(hand.label, "Raise hand")
        let window = app.windows.firstMatch.frame
        for (emoji, name) in [("👍", "Thumbs up"), ("🎉", "Party"), ("👏", "Clapping"), ("🥰", "Love"), ("😄", "Laugh"), ("👎", "Thumbs down")] {
            let one = app.buttons["call-react \(emoji)"]
            XCTAssertTrue(one.isHittable && window.contains(one.frame), emoji)
            XCTAssertEqual(one.label, name)
        }
        shot("call-reactions")
        hand.tap()
        let ours = seen("You raised a hand")
        XCTAssertTrue(ours.waitForExistence(timeout: 30), "our hand over the call")
        XCTAssertEqual(reactions.label, "Reactions, your hand is up")
        try await atBob.eventually("ann's hand at bob", in: self) { up() == [false] }

        tap(reactions, until: hand, "the emoji")
        app.buttons["call-react 👏"].tap()
        try await atBob.eventually("ann's applause at bob", in: self) { atBob.state?.emoji.map(\.emoji) == ["👏"] }
        try await atBob.eventually("over, and the hand still up", in: self) { atBob.state?.emoji.isEmpty == true && up() == [false] }

        bobs.gesture { try await $0.setHand(raised: true) }
        let his = seen("bob\(run) raised a hand")
        // (Awaited: his session runs on the main actor, which a wait for an element would hold.)
        try await eventually("bob's hand", seconds: 30) { his.exists }
        bobs.gesture { try await $0.react(emoji: "🎉") }
        let party = seen("bob\(run) reacted with 🎉")
        try await eventually("bob's emoji", seconds: 30) { party.exists }
        shot("call-gestures")
        XCTAssertTrue(party.waitForNonExistence(timeout: 10), "for a moment")
        XCTAssertTrue(ours.exists && his.exists)

        tap(reactions, until: hand, "the hand to lower")
        XCTAssertEqual(hand.label, "Lower hand")
        hand.tap()
        XCTAssertTrue(ours.waitForNonExistence(timeout: 30), "our hand down")
        try await atBob.eventually("ann's hand down at bob", in: self) { up() == [true] }
        // He leaves with his hand up: it goes with him.
        bobs.leave()
        try await eventually("bob's hand gone with him", seconds: 30) { !his.exists }
    }

    /// Rung on a device that has just signed in and is still to be confirmed (DeviceCheckView.swift):
    /// the ring stands over that step, and answering it goes past the step, into the call. The
    /// rooms then say that the device is not verified. As Android's
    /// `aCallIsAnsweredFromTheStepAfterSigningIn`.
    func testACallIsAnsweredFromTheStepAfterSigningIn() async throws {
        try needsAnSfu()
        let lab = try Lab()
        let run = Lab.run
        let me = "una\(run)"
        let mine = try await lab.register(me, "una-secret-1")
        try await lab.register("bob\(run)", "bob-secret-1")
        let bob = try await Peer.signIn(lab, "bob\(run)", "bob-secret-1")
        let first = try await Peer.signIn(lab, me, "una-secret-1")
        try await eventually("the first device verified", seconds: 60) { first.security?.device == .verified }
        let room = "Wheel \(run)"
        let roomId = try await bob.client.createRoom(name: room, invite: [mine.userId], encrypted: true, space: nil)
        try await eventually("una in the room", seconds: 60) { (try? await first.client.joinRoom(roomId: roomId)) != nil }

        app.launchArguments += ["--no-microphone"]
        signIn(lab, me, "una-secret-1", device: .confirm)
        let atBob = CallSeen()
        let bobs = CallSession(client: bob.client, roomId: roomId, roomName: room, encrypted: true, standIn: true) { atBob.state = $0 }
        bobs.start()
        try await says(element("ring-told"), "bob\(run) is calling, in \(room)", "the ring over the step")
        XCTAssertTrue(element("device-check-title").exists, "the step still open")
        shot("ring-over-confirm")
        element("ring-answer").tap()
        try await eventually("the call's own screen", seconds: 30) { self.element("call-screen").exists }
        try await atBob.eventually("una in the call, at bob", seconds: 60, in: self) { atBob.state?.members.count == 2 }
        XCTAssertFalse(element("device-check-title").exists, "past the step")
        element("call-leave").tap()
        try await eventually("the call left") { !self.element("call-screen").exists }
        bobs.leave()
        XCTAssertFalse(element("device-check-title").exists, "the step does not come back")
    }

    /// The ring, the call's own screen and its bar in the theme's roles (design step 9d),
    /// pictured as `step9d-<what>-<look>`, before and after. Bob rings in each look, the app
    /// started anew in it: the ring over the rooms, who calls in title small, declined. Then
    /// he rings once more and ann answers: the call's own screen, once (it is dark in every
    /// look), and its bar over the conversation in each look, chosen in the settings while
    /// the call goes on.
    func testTheRingTheCallAndItsBarInEachLook() async throws {
        try needsAnSfu()
        // (Every look pictured, even where something before it was not as it should be.)
        continueAfterFailure = true
        let lab = try Lab()
        let run = Lab.run
        let me = "ann\(run)"
        let mine = try await lab.register(me, "ann-secret-1")
        try await lab.register("bob\(run)", "bob-secret-1")
        let bob = try await Peer.signIn(lab, "bob\(run)", "bob-secret-1")
        let room = "Wheel \(run)"
        let roomId = try await bob.client.createRoom(name: room, invite: [mine.userId], encrypted: true, space: nil)

        app.launchArguments += ["--no-microphone"]
        signIn(lab, me, "ann-secret-1")
        let start = element("call-start")
        expandSection("Invites")
        let accept = app.buttons["accept \(room)"]
        XCTAssertTrue(accept.waitForExistence(timeout: 60), "the invitation")
        tap(accept, until: start, "the conversation")

        for look in ["light", "dark", "black"] {
            startAgainForCalls(in: look)
            let atBob = CallSeen()
            let bobs = CallSession(client: bob.client, roomId: roomId, roomName: room, encrypted: true, standIn: true) { atBob.state = $0 }
            bobs.start()
            try await says(element("ring-told"), "bob\(run) is calling, in \(room)", "\(look): the ring")
            settle()
            shot("step9d-ringing-\(look)")
            element("ring-decline").tap()
            try await eventually("\(look): the ring gone") { !self.element("ring").exists }
            try await atBob.eventually("\(look): bob out of the call", seconds: 60, in: self) { atBob.state?.over == true }
        }

        // Bob rings once more, and is answered: the call's own screen, then its bar over the
        // conversation.
        startAgainForCalls(in: "light")
        let atBob = CallSeen()
        let bobs = CallSession(client: bob.client, roomId: roomId, roomName: room, encrypted: true, standIn: true) { atBob.state = $0 }
        bobs.start()
        try await says(element("ring-told"), "bob\(run) is calling, in \(room)", "the ring to answer")
        element("ring-answer").tap()
        let screen = element("call-screen")
        try await eventually("the call's own screen", seconds: 30) { screen.exists }
        try await says(element("call-told"), "In the call with bob\(run).", "in the call with bob")
        settle()
        shot("step9d-call")
        // Its buttons side by side, 12 points apart (Space.m), as the web's call bar has them
        // (design step 10; they were 14); 4 (Space.xs) where that is too wide for the device, as
        // the seven of them are on this one. The bar keeps 16 (Space.l) free on both sides.
        let buttons = ["call-microphone", "call-camera", "call-speaker", "call-share-screen", "call-reactions", "call-back", "call-leave"]
            .map { element($0) }.filter(\.exists).map(\.frame)
        XCTAssertGreaterThanOrEqual(buttons.count, 5, "the call's buttons: \(buttons)")
        let wide = buttons.map(\.width).reduce(0, +) + 12 * CGFloat(buttons.count - 1)
        let apart: CGFloat = wide <= app.windows.firstMatch.frame.width - 32 ? 12 : 4
        for (one, next) in zip(buttons, buttons.dropFirst()) where abs(one.midY - next.midY) < 1 {
            XCTAssertEqual(next.minX - one.maxX, apart, accuracy: 1, "the call's buttons \(apart) apart: \(one) and \(next)")
        }
        element("call-back").tap()
        let bar = element("in-call-bar")
        try await eventually("the conversation, with the call's bar", seconds: 30) { !screen.exists && self.element("composer").exists && bar.exists }
        let row = app.buttons["room \(room)"]
        inEachLook("step9d-in-call-bar", away: { self.back() }, again: { self.tap(row, until: bar, "the call's bar, over the conversation") })
        let out = element("call-leave")
        still(out)
        out.tap()
        try await eventually("out of the call", seconds: 30) { !bar.exists }
        bobs.leave()
        try await atBob.eventually("bob out of the call", in: self) { atBob.state?.over == true }
    }

    /// The app started again in `look` (light, dark or black), still signed in and without a
    /// microphone, at the room list.
    private func startAgainForCalls(in look: String) {
        app.terminate()
        app.launchArguments = ["--mute", "--no-microphone", "-brightness", look]
        app.launch()
        XCTAssertTrue(app.navigationBars.firstMatch.waitForExistence(timeout: 60), "the app, in \(look)")
        // (The app opens again the conversation that was open: back to the list from it.)
        if app.buttons["room-title"].waitForExistence(timeout: 5) {
            back()
            _ = app.buttons["room-title"].waitForNonExistence(timeout: 10)
        }
        XCTAssertTrue(app.buttons["account"].waitForExistence(timeout: 30), "the room list, in \(look)")
    }

    /// A call in a conversation of two is a phone call: rung, answered, and hung up by the
    /// one who called, it is over here too, and nobody is rung again. An iPhone that answered
    /// a ring from Element X stayed in the call alone, "Calling …", and rang the caller back
    /// when they hung up (build 1172, 2 December 2026); Element X ends it, and so does the
    /// core now (calls.rs), on Android and the web too. A group call continues
    /// with the remaining participants, as in `testACallIsBegunJoinedByAnotherAndLeft`.
    func testACallOfTwoEndsWhenTheOtherHangsUpAndRingsNobodyBack() async throws {
        try await aRungCallOfTwoEndsWhenTheCallerHangsUp(direct: true)
    }

    /// The same in a room of two that is no conversation of two here (made as a room, and
    /// joined without the app's marking it): a call that rang is a phone call all the same.
    /// An iPhone in such a room stayed in the call alone, "Calling …", half a minute after the
    /// one who called had hung up (a test on the phone, 3 December 2026).
    func testARungCallInARoomOfTwoEndsWhenTheCallerHangsUp() async throws {
        try await aRungCallOfTwoEndsWhenTheCallerHangsUp(direct: false)
    }

    /// Bob calls ann in a room of two, `direct` a conversation of two or a room; she answers,
    /// he hangs up: her call ends, and nobody is rung again.
    private func aRungCallOfTwoEndsWhenTheCallerHangsUp(direct: Bool) async throws {
        try needsAnSfu()
        let lab = try Lab()
        let run = Lab.run
        let me = "ann\(run)"
        // (Signed in through the API too: what she put in the room is read at the end.)
        let mine = try await lab.register(me, "ann-secret-1", signedIn: true)
        try await lab.register("bob\(run)", "bob-secret-1")
        let bob = try await Peer.signIn(lab, "bob\(run)", "bob-secret-1")
        // Bob's conversation with her, as "Chat with someone" makes one; or a room of theirs.
        let roomId = direct
            ? try await bob.client.startDirectChat(userId: mine.userId)
            : try await bob.client.createRoom(name: "Kiln \(run)", invite: [mine.userId], encrypted: true, space: nil)

        app.launchArguments += ["--no-microphone"]
        signIn(lab, me, "ann-secret-1")
        let start = element(direct ? "call-voice" : "call-start")
        expandSection("Invites")
        let accept = app.buttons.matching(NSPredicate(format: "identifier BEGINSWITH 'accept '")).firstMatch
        XCTAssertTrue(accept.waitForExistence(timeout: 60), "the invitation to talk")
        tap(accept, until: start, "the conversation")

        // What bob is rung for: nothing, all along.
        let atBobRung = PeerRings()
        let bobRung = bob.client.subscribeRings(listener: atBobRung)
        defer { bobRung.cancel() }
        // He calls, and she answers: in the call with him, on its own screen.
        let atBob = CallSeen()
        let bobs = CallSession(client: bob.client, roomId: roomId, roomName: direct ? me : "Kiln \(run)", encrypted: true,
                               standIn: true) { atBob.state = $0 }
        bobs.start()
        try await says(element("ring-told"), direct ? "bob\(run) is calling" : "bob\(run) is calling, in Kiln \(run)", "the ring")
        element("ring-answer").tap()
        try await eventually("the call's own screen", seconds: 30) { self.element("call-screen").exists }
        let told = element("call-told")
        try await says(told, "In the call with bob\(run).", "in the call with bob")
        try await atBob.eventually("ann in the call, at bob", seconds: 60, in: self) { atBob.state?.members.count == 2 }
        // A while together: past the ten seconds in which a call that would ring waits for
        // memberships it cannot read yet.
        try await Task.sleep(for: .seconds(12))
        XCTAssertTrue(element("call-screen").exists, "still in the call with bob")

        // He hangs up: her call is over too, without a word of trouble, and the call's screen
        // and bar are gone. Until then it says that he left: not that it calls him, nor that
        // nobody has come yet (an iPhone said "Calling …" for two seconds, 4 December 2026).
        bobs.leave()
        var waiting: [String] = []
        var left: [String] = []
        let until = Date().addingTimeInterval(30)
        while Date() < until, let says = callScreenSays() {
            if let said = says.waiting, !waiting.contains(said) { waiting.append(said) }
            if let said = says.left, !left.contains(said) { left.append(said) }
        }
        XCTAssertEqual(waiting, [], "her call, after he hung up")
        XCTAssertTrue(left.contains("bob\(run) left"), "her call said he left: \(left)")
        try await atBob.eventually("bob out of the call", in: self) { atBob.state?.over == true }
        try await eventually("her call over too", seconds: 30) {
            !self.element("call-screen").exists && !self.element("in-call-bar").exists
        }
        XCTAssertFalse(element("call-calling").exists, "calling him back")
        // And he is not rung back.
        try await Task.sleep(for: .seconds(15))
        XCTAssertEqual(atBobRung.rung, [], "bob rung back")
        // Nor was he rung while he was in the call, which he would hear of only once he had
        // hung up, the ring still good: her answer put no ring in the room. (A ring of hers
        // is an encrypted event that is not sticky: her membership of the call is sticky,
        // and its keys go to devices, not into the room.)
        let rang = try await mine.events(in: roomId).filter {
            $0["sender"] as? String == mine.userId
                && ["m.room.encrypted", "org.matrix.msc4075.rtc.notification"].contains($0["type"] as? String ?? "")
                && $0["sticky"] == nil && $0["msc4354_sticky"] == nil
        }
        XCTAssertEqual(rang.count, 0, "rings from her answer: \(rang)")
    }

    /// What a call does when the homeserver it goes through, with the SFU inside it (as in
    /// production since 2026-11-15), goes away for a while: it stops answering while a
    /// microphone is on its way to the SFU, and dies (on 2026-12-11 a homeserver restarted for
    /// a deploy right as the web app joined a call, and its microphone stayed off for the rest
    /// of the call); it restarts, as for an upgrade, sending everyone a leave with action
    /// RECONNECT on its way out; it dies and comes straight back (LiveKit's library tries to
    /// resume and is sent back to join again); it restarts and is gone for five seconds in
    /// between. After each, what went out before goes out again, and a microphone that was
    /// muted stays muted. The lab proxy restarts it
    /// (scripts/lab.sh restart-server). As Android's `aCallComesBackAfterTheServerOrTheSfuRestarts`,
    /// on the lab server of its own for that, which cuts nobody else's calls:
    /// `SMALTINO_IOS_TEST=CallTests/testACallComesBackAfterTheServerOrTheSfuRestarts scripts/ios.sh test restarts`.
    func testACallComesBackAfterTheServerOrTheSfuRestarts() async throws {
        let environment = ProcessInfo.processInfo.environment
        guard environment["SMALTINO_RESTARTS"] == "1", let proxy = environment["SMALTINO_PROXY"], !proxy.isEmpty else {
            throw XCTSkip("against the lab server that is restarted for it: scripts/ios.sh test restarts")
        }
        try needsAnSfu()
        let lab = try Lab()
        let run = Lab.run
        let me = "ann\(run)"
        let mine = try await lab.register(me, "ann-secret-1")
        try await lab.register("bob\(run)", "bob-secret-1")
        let bob = try await Peer.signIn(lab, "bob\(run)", "bob-secret-1")
        let room = "Kiln \(run)"
        let roomId = try await bob.client.createRoom(name: room, invite: [mine.userId], encrypted: true, space: nil)

        app.launchArguments += ["--no-microphone"]
        signIn(lab, me, "ann-secret-1")
        let start = element("call-start")
        expandSection("Invites")
        let accept = app.buttons["accept \(room)"]
        XCTAssertTrue(accept.waitForExistence(timeout: 60), "the invitation")
        tap(accept, until: start, "the conversation, with the way into a call")
        start.tap()
        let told = element("call-told")
        try await eventually("the SFU reached") { self.value(of: told).contains("connected") }
        // Bob comes into the call. Once his call has reached the SFU, and before his
        // microphone goes out (the next thing it does, on this thread), the server stops
        // answering (scripts/lab.sh restart-server freeze); a moment later it dies and comes
        // back. His microphone goes out all the same.
        let atBob = CallSeen()
        var freezing = false
        var frozen: Said?
        let bobs = CallSession(client: bob.client, roomId: roomId, roomName: room, encrypted: true, standIn: true) { state in
            atBob.state = state
            guard state.connected, !freezing else { return }
            freezing = true
            frozen = Self.freezeLab(proxy)
        }
        bobs.start()
        let reconnecting = "Reconnecting to the call…"
        let microphone = element("call-microphone")
        // Each is in the call with the other, with the SFU reached and nothing wrong, and
        // hears them: what is heard is what came through the SFU since it was reached. All of
        // Bob that goes out is his microphone. One who is muted stays muted.
        func together(_ what: String, annMuted: Bool = false) async throws {
            try await eventually("\(what): ann in the call with bob, nothing wrong", seconds: 90) {
                told.exists && told.label == "In the call with bob\(run)." && self.value(of: told).contains("connected")
            }
            try await atBob.eventually("\(what): bob in the call with ann, nothing wrong", seconds: 90, in: self) {
                atBob.state.map { $0.connected && $0.problem == nil && $0.members.count == 2 } == true
            }
            try await eventually("\(what): bob heard, at ann", seconds: 60) { self.value(of: told).contains("heard") }
            try await atBob.eventually("\(what): ann heard, at bob", seconds: 60, in: self) { atBob.state?.heard.isEmpty == false }
            XCTAssertEqual(atBob.state?.muted, false, "\(what): bob's microphone")
            XCTAssertEqual(microphone.label, annMuted ? "Unmute the microphone" : "Mute the microphone", "\(what): ann's microphone")
        }
        try await atBob.eventually("the server frozen as bob reached the SFU", seconds: 60, in: self) {
            frozen != nil || atBob.state?.over == true
        }
        let said = try XCTUnwrap(frozen, "bob's call over before it reached the SFU: \(atBob)")
        XCTAssertNil(said.problem, "the server frozen")
        try await Task.sleep(for: .seconds(2))
        try await restartLab(proxy, ["restart-server", "kill"])
        try await together("after the server died while bob's microphone was on its way")

        // The homeserver restarts. Right after, ann turns her camera on (when LiveKit's
        // library may not have noticed yet that its connection went), and bob sees it.
        try await restartLab(proxy, ["restart-server"])
        element("call-camera").tap()
        try await atBob.eventually("her camera, at bob", seconds: 90, in: self) { atBob.state?.pictures.count == 1 }
        try await together("after the homeserver restarted")

        // Ann mutes. It dies and comes straight back: both are back by themselves, Ann muted
        // still. She unmutes. Through the new SFU, her camera, turned off and on again,
        // reaches bob. (That ann is told is not looked for here: since LiveKit's Swift SDK
        // 2.21.0 the library joins the new SFU again within a second of the old one's death,
        // and the words are gone again before the lab proxy has answered. With the server gone
        // for a while, below, she is told.)
        microphone.tap()
        try await eventually("ann's microphone, silent") { microphone.label == "Unmute the microphone" }
        try await restartLab(proxy, ["restart-server", "kill"])
        try await together("after the SFU came straight back", annMuted: true)
        microphone.tap()
        try await eventually("ann's microphone, heard again") { microphone.label == "Mute the microphone" }
        try await together("after ann unmuted")
        element("call-camera").tap()
        try await atBob.eventually("her camera gone, at bob", in: self) { atBob.state?.pictures.isEmpty == true }
        element("call-camera").tap()
        try await atBob.eventually("her camera again, at bob", seconds: 60, in: self) { atBob.state?.pictures.count == 1 }

        // It stops and is gone for five seconds. Both are told, and both come back, her
        // camera on as it was.
        let restarting = Task { try await self.restartLab(proxy, ["restart-server", "stop", "5"]) }
        try await eventually("ann told, with the server down", seconds: 60) { told.exists && told.label.contains(reconnecting) }
        try await atBob.eventually("bob told, with the server down", seconds: 60, in: self) { atBob.state?.problem == .reconnecting }
        try await restarting.value
        try await together("after the SFU was back")
        try await atBob.eventually("her camera on again, at bob", seconds: 60, in: self) { atBob.state?.pictures.count == 1 }
        shot("call-back")

        element("call-leave").tap()
        bobs.leave()
        try await atBob.eventually("bob out of the call", in: self) { atBob.state?.over == true }
    }

    /// What the lab proxy said when it was asked to freeze the lab server: nothing wrong, or what was.
    final class Said: @unchecked Sendable {
        var problem: String? = "no answer within 60 s"
    }

    /// Has the lab proxy freeze the lab server (scripts/lab.sh restart-server freeze), and
    /// waits for that here, holding up the thread it is called on: for what must not go on
    /// before the server has stopped answering.
    nonisolated private static func freezeLab(_ proxy: String) -> Said {
        var asked = URLRequest(url: URL(string: "\(proxy)/_proxy/lab")!)
        asked.httpMethod = "POST"
        asked.setValue("application/json", forHTTPHeaderField: "Content-Type")
        asked.httpBody = try? JSONSerialization.data(withJSONObject: ["restart": ["restart-server", "freeze"]])
        asked.timeoutInterval = 60
        let said = Said()
        let done = DispatchSemaphore(value: 0)
        URLSession.shared.dataTask(with: asked) { answer, response, error in
            let status = (response as? HTTPURLResponse)?.statusCode ?? 0
            said.problem = status == 200 ? nil : "\(status) \(error.map { "\($0)" } ?? String(decoding: answer ?? Data(), as: UTF8.self))"
            done.signal()
        }.resume()
        _ = done.wait(timeout: .now() + 60)
        return said
    }

    /// Has the lab proxy run scripts/lab.sh with these words: nothing on the simulator can.
    private func restartLab(_ proxy: String, _ words: [String]) async throws {
        var asked = URLRequest(url: URL(string: "\(proxy)/_proxy/lab")!)
        asked.httpMethod = "POST"
        asked.setValue("application/json", forHTTPHeaderField: "Content-Type")
        asked.httpBody = try JSONSerialization.data(withJSONObject: ["restart": words])
        asked.timeoutInterval = 120
        let (answer, response) = try await URLSession.shared.data(for: asked)
        let status = (response as? HTTPURLResponse)?.statusCode ?? 0
        guard status == 200 else {
            throw LabError(what: "the lab proxy, \(words): \(status) \(String(decoding: answer, as: UTF8.self))")
        }
    }

    /// Skips a test of a call with sound where the lab server has no SFU (scripts/ios.sh
    /// says which has: the lab asaroton has one inside it; the lab Synapse none).
    private func needsAnSfu() throws {
        guard let port = ProcessInfo.processInfo.environment["SMALTINO_SFU"], !port.isEmpty else {
            throw XCTSkip("no SFU at this lab server: calls with sound are tried against the lab asaroton")
        }
    }

    /// What an element says of itself besides its words: the call's bar says "connected" and
    /// "heard" there.
    private func value(of element: XCUIElement) -> String {
        element.exists ? (element.value as? String) ?? "" : ""
    }

    /// Whether the room's row says that a call is going on. (The row speaks as one thing:
    /// its mark is found in what it says.)
    private func marked(_ row: XCUIElement) -> Bool {
        row.exists && row.label.contains("A call is going on")
    }

    /// What the call's own screen says, in one look, while it is there (nil once it is gone):
    /// that it is calling, or that nobody else is in the call yet (`waiting`); who it says
    /// left. (A snapshot, which a screen that goes as it is read does not fail the test on.)
    private func callScreenSays() -> (waiting: String?, left: String?)? {
        guard let screen = try? element("call-screen").snapshot() else { return nil }
        var waiting: String?
        var left: String?
        func look(_ one: XCUIElementSnapshot) {
            switch one.identifier {
            case "call-calling": waiting = one.label
            case "call-told" where one.label.contains("Nobody else is yet"): waiting = one.label
            case "call-left": left = one.label
            default: break
            }
            one.children.forEach(look)
        }
        look(screen)
        return (waiting, left)
    }

    /// Waits until `element` is there and says exactly `text`.
    private func says(_ element: XCUIElement, _ text: String, _ what: String) async throws {
        try await eventually("\(what): \"\(text)\"") { element.exists && element.label == text }
    }

    /// Back from the conversation to the list, where `row` is. (Touched again while the
    /// conversation is still there: iOS's offer to keep the password can take the touch.)
    private func backToTheList(_ row: XCUIElement) async throws {
        try await eventually("the room list again") {
            if app.buttons["room-title"].exists { back() }
            return row.waitForExistence(timeout: 3)
        }
    }
}

/// The room's state says who is in its call: each device that is in it has an event of its
/// own there (MatrixRTC, MSC3401 and MSC4143).
private let callMember = "org.matrix.msc3401.call.member"

extension Someone {
    /// Makes a room in which everyone may say that they are in its call, as a room made by
    /// the app is (in a plain room only who runs it may write to its state), and invites
    /// `invite` to it.
    func createRoomForCalls(named name: String, invite: [String]) async throws -> String {
        let answer = try await lab.call("POST", "/_matrix/client/v3/createRoom", [
            "name": name, "preset": "private_chat", "invite": invite,
            "power_level_content_override": ["events": [callMember: 0]],
        ], token: token)
        return answer["room_id"] as! String
    }

    /// Where this account's part in a room's call is said, in the room's state: under its
    /// own name and that of the device it is signed in on here.
    private func callMembership() async throws -> (key: String, device: String) {
        let who = try await lab.call("GET", "/_matrix/client/v3/account/whoami", token: token)
        let device = who["device_id"] as! String
        return ("_\(userId)_\(device)", device)
    }

    /// Comes into the room's call the way a call app does: an event of their own in the
    /// room's state that says so, for their device. (No media: nothing is sent anywhere.)
    func joinCall(in roomId: String) async throws {
        let (key, device) = try await callMembership()
        try await setState(callMember, key: key, [
            "application": "m.call", "call_id": "", "scope": "m.room", "device_id": device,
            "expires": 3_600_000,
            "focus_active": ["type": "livekit", "focus_selection": "oldest_membership"],
            "foci_preferred": [["type": "livekit", "livekit_service_url": "https://sfu.example", "livekit_alias": roomId]],
        ], in: roomId)
    }

    /// Leaves the room's call: the same event, emptied.
    func leaveCall(in roomId: String) async throws {
        try await setState(callMember, key: try await callMembership().key, [:], in: roomId)
    }

    /// Tells the room that a call started (MSC4075), as a call app does once it is in the
    /// call: to everyone in it, ringing them (`ring`) or not (`notification`).
    @discardableResult
    func tellOfCall(_ kind: String, in roomId: String) async throws -> String {
        let room = roomId.addingPercentEncoding(withAllowedCharacters: .alphanumerics) ?? roomId
        let answer = try await lab.call("PUT", "/_matrix/client/v3/rooms/\(room)/send/org.matrix.msc4075.rtc.notification/\(UUID().uuidString)", [
            "m.mentions": ["room": true], "notification_type": kind, "m.call.intent": "audio",
            "sender_ts": Int(Date().timeIntervalSince1970 * 1000), "lifetime": 30_000,
        ], token: token)
        return answer["event_id"] as! String
    }
}

/// What the other side of a call in a test (a `CallSession` of its own) last told.
@MainActor
final class CallSeen: CustomStringConvertible {
    /// LiveKit says all it does, in the system log of the simulator, for a test that fails.
    private static let saying: Void = LiveKitSDK.setLogLevel(.debug)

    init() { _ = Self.saying }

    var state: CallState? {
        didSet { if state?.left != nil { saidLeft = true } }
    }
    /// Whether it ever told that someone had left.
    private(set) var saidLeft = false

    /// Waits until `check` holds, as `AppTest.eventually`; one that does not says what was
    /// last told here.
    func eventually(_ what: String, seconds: Double = 30, in test: AppTest, _ check: () -> Bool) async throws {
        let until = Date().addingTimeInterval(seconds)
        while Date() < until {
            if check() { return }
            test.notNowToSavingThePassword(seconds: 0)
            try await Task.sleep(for: .milliseconds(500))
        }
        XCTFail("not within \(Int(seconds)) s: \(what); it last told: \(self)")
    }

    /// What it last told, for a test that failed.
    var description: String {
        guard let state else { return "nothing told" }
        return "status \(state.status.map { "\($0)" } ?? "none"), \(state.members.count) in it, connected \(state.connected), "
            + "heard \(state.heard.count), problem \(state.problem.map { "\($0)" } ?? "none"), over \(state.over)"
    }
}

/// Who called, for each ring a peer heard of (as the core has them, on its own threads).
final class PeerRings: RingListener, @unchecked Sendable {
    private let lock = NSLock()
    private var heard: [String] = []
    var rung: [String] { lock.withLock { heard } }
    func onRings(rings: [Ring]) {
        lock.withLock { heard += rings.filter(\.rings).map(\.caller.userId) }
    }
}

/// A conversation a peer in these tests has open without reading it.
private final class CallTalkNotRead: TimelineListener, @unchecked Sendable {
    func onUpdate(items: [TimelineItem]) {}
}
