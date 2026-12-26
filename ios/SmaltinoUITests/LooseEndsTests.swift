import XCTest

/// What iOS had only in part among rooms, people and messages, made whole: a room seen from
/// a link before it is joined; a link to a message in a thread; a file of the room gone to
/// in the conversation; files laid ready that wait with their conversation; others'
/// statuses; knocking; an upgraded room listed once; a poll asked with `/poll`. Each against
/// the lab server, the other side checked there.
final class LooseEndsTests: FurnitureTest {
    /// A person's or a room's address written out in a message leads there, as it was written.
    /// Not in mail, between backticks, in a page's address or in code.
    func testATypedAddressOpensThePersonAndShowsTheRoom() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "ida\(run)"
        try await lab.register(me, "ida-secret-1")
        let mo = try await lab.register("mo\(run)", "mo-secret-1", signedIn: true)
        let pia = try await lab.register("pia\(run)", "pia-secret-1", signedIn: true)
        let myId = "@\(me):\(mo.server)"
        let (hall, studio) = ("Hall \(run)", "Studio \(run)")
        let alias = "#studio-\(run):\(mo.server)"
        let studioId = try await mo.createPublicRoom(named: studio, alias: "studio-\(run)")
        let hallId = try await mo.createRoom(named: hall, invite: [myId, pia.userId])
        try await pia.join(hallId)
        let id = pia.userId
        // (Whether a word is a link is seen by what a touch on it does; these do nothing.)
        let code = "Code \(id)"
        try await mo.send(code, html: "<code>\(code)</code>", to: hallId)
        let literal = "` \(id) `"
        try await mo.send(literal, to: hallId)
        try await mo.send("(\(id)),", to: hallId)
        try await mo.send("Bold \(alias)", html: "<b>\(alias)</b>", to: hallId)

        signIn(lab, me, "ida-secret-1")
        accept(hall, saying: alias)
        let person = element("person-id")
        let preview = element("room-preview")
        XCTAssertTrue(message(literal).waitForExistence(timeout: 30), "between backticks")
        message(literal).coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.4)).tap()
        XCTAssertFalse(person.waitForExistence(timeout: 3), "no link between backticks")
        shot("typed-addresses")
        touchLink(message("(\(id)),"), "who that is") { person.exists }
        XCTAssertEqual(person.label, id)
        element("person-close").tap()
        XCTAssertTrue(person.waitForNonExistence(timeout: 15), "the conversation again")

        touchLink(message(alias), "the room, among the sender's formatting") { preview.exists }
        try await eventually("the right room") { preview.label.contains(studio) }
        let joined = try await mo.joined(in: studioId)
        XCTAssertFalse(joined.contains(myId), "looking at the room did not join it")
    }

    /// A link to a room she is not in, by its ID, shows what the room is before it is
    /// joined (its name, topic, how many are in it, who may join); joined, it opens. A link
    /// to a room she is in, by its address, opens it without a question.
    func testALinkToARoomShowsItBeforeItIsJoined() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "ida\(run)"
        try await lab.register(me, "ida-secret-1")
        let mo = try await lab.register("mo\(run)", "mo-secret-1", signedIn: true)
        let pat = try await lab.register("pat\(run)", "pat-secret-1", signedIn: true)
        let myId = "@\(me):\(mo.server)"
        let (hall, studio, yard) = ("Hall \(run)", "Studio \(run)", "Yard \(run)")
        // A room she is not in, with a topic and two in it; one she is in, with an address.
        let studioId = try await mo.createPublicRoom(named: studio, alias: "studio-\(run)")
        try await mo.setState("m.room.topic", ["topic": "wheels, kilns and the long table"], in: studioId)
        try await pat.join(studioId)
        try await mo.send("welcome to the studio", to: studioId)
        let yardId = try await mo.createPublicRoom(named: yard, alias: "yard-\(run)")
        try await mo.send("the yard is swept", to: yardId)
        // The links, said in a third room.
        let hallId = try await mo.createRoom(named: hall, invite: [myId])
        let toStudio = "https://matrix.to/#/\(studioId)?via=\(mo.server)"
        try await mo.send(toStudio, to: hallId)
        let toYard = "https://matrix.to/#/%23yard-\(run):\(mo.server)"
        try await mo.send(toYard, to: hallId)

        signIn(lab, me, "ida-secret-1")
        // She is in the yard already.
        try await mo.invite(myId, to: yardId)
        accept(yard, saying: "the yard is swept")
        back()
        accept(hall, saying: toYard)

        // The studio, by its ID: what it is, before anything is joined.
        let join = app.buttons["link-join"]
        touchLink(message(toStudio), "the question before joining") { join.exists }
        XCTAssertTrue(showing("Join this room?").exists, "the question")
        let preview = element("room-preview")
        XCTAssertTrue(preview.waitForExistence(timeout: 30), "what the room is")
        try await eventually("its name, topic, people and rule") {
            let said = preview.label
            return said.contains(studio) && said.contains("wheels, kilns and the long table") && said.contains("2 people")
                && said.contains("Anyone can join.")
        }
        shot("link-room-preview")
        let before = try await mo.joined(in: studioId)
        XCTAssertFalse(before.contains(myId), "not joined by looking")
        // Joined from there: the room opens.
        XCTAssertEqual(join.label, "Join")
        join.tap()
        XCTAssertTrue(message("welcome to the studio").waitForExistence(timeout: 60), "the studio, joined and opened")
        XCTAssertTrue(element("room-title").label.contains(studio), element("room-title").label)
        try await eventually("in the studio, at the server") { try await mo.joined(in: studioId).contains(myId) }

        // The yard, by its address: hers already, opened without a question.
        back()
        touch(app.buttons["room \(hall)"], until: message(toYard), "the hall again")
        touchLink(message(toYard), "the yard") { self.message("the yard is swept").exists }
        XCTAssertFalse(join.exists, "nothing asked: she is in that room")
        XCTAssertTrue(element("room-title").label.contains(yard), element("room-title").label)
        shot("link-room-joined-already")
    }

    /// A link to a message that was said in a thread opens that thread at it, over the
    /// conversation, which goes to the message the thread hangs under: from the room itself,
    /// and from another room.
    func testALinkToAMessageInAThreadOpensThatThread() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "una\(run)"
        try await lab.register(me, "una-secret-1")
        let yke = try await lab.register("yke\(run)", "yke-secret-1", signedIn: true)
        let myId = "@\(me):\(yke.server)"
        let (room, notes) = ("Firing log \(run)", "Notes \(run)")
        let roomId = try await yke.createRoom(named: room, invite: [myId])
        let root = try await yke.send("when do we fire the big kiln?", to: roomId)
        let answer = try await yke.sayInThreadOf(root, "on Saturday, if the wood is dry", in: roomId)
        try await yke.sayInThreadOf(root, "and it is, under the tarp", in: roomId)
        for n in 1...30 { try await yke.send("shelf \(n) is loaded", to: roomId) }
        let link = "https://matrix.to/#/\(roomId)/\(answer)"
        try await yke.send(link, to: roomId)
        let notesId = try await yke.createRoom(named: notes, invite: [myId])
        try await yke.send("as was said in the log: \(link)", to: notesId)

        signIn(lab, me, "una-secret-1")
        accept(notes, saying: "as was said in the log")
        back()
        accept(room, saying: link)
        let found = message("on Saturday, if the wood is dry")
        XCTAssertFalse(found.exists, "an answer in a thread is not in the conversation")

        // From the room itself: the thread opens, with the answer in sight.
        touchLink(message(link), "the thread the link leads into") { self.element("thread-title").exists }
        XCTAssertTrue(element("thread-title").label.contains(room), element("thread-title").label)
        XCTAssertTrue(found.waitForExistence(timeout: 30), "the answer the link names")
        try await eventually("the answer in sight") { self.inSight(found) }
        XCTAssertTrue(message("when do we fire the big kiln?").exists, "under the message the thread hangs under")
        XCTAssertTrue(element("composer").exists, "a thread to answer in")
        shot("link-in-thread")
        // Back: the conversation, at the message the thread hangs under.
        back()
        XCTAssertTrue(element("thread-title").waitForNonExistence(timeout: 15), "the thread left")
        shot("thread-left")
        let asked = message("when do we fire the big kiln?")
        XCTAssertTrue(asked.waitForExistence(timeout: 30), "the message the thread hangs under, in the conversation")
        try await eventually("that message in sight") { self.inSight(asked) }
        XCTAssertTrue(element("room-title").label.contains(room), element("room-title").label)

        // From another room: the room is opened, and the thread over it.
        back()
        touch(app.buttons["room \(notes)"], until: message("as was said in the log"), "the notes")
        touchLink(message("as was said in the log"), "the thread, from another room", patience: 20) {
            self.element("thread-title").exists
        }
        XCTAssertTrue(element("thread-title").label.contains(room), element("thread-title").label)
        XCTAssertTrue(found.waitForExistence(timeout: 30), "the answer the link names")
        try await eventually("the answer in sight") { self.inSight(found) }
        shot("link-in-thread-elsewhere")
        back()
        XCTAssertTrue(asked.waitForExistence(timeout: 30), "the log's conversation under it")
        XCTAssertTrue(element("room-title").label.contains(room), element("room-title").label)
    }

    /// A file among the room's files leads to the message it came with: the info is left,
    /// and the conversation goes to it, far up as it is.
    func testAFileOfTheRoomIsShownInTheConversation() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "kai\(run)"
        try await lab.register(me, "kai-secret-1")
        let lou = try await lab.register("lou\(run)", "lou-secret-1", signedIn: true)
        let myId = "@\(me):\(lou.server)"
        let room = "Recipes \(run)"
        let roomId = try await lou.createRoom(named: room, invite: [myId])
        try await lou.send("the recipes follow", to: roomId)
        try await lou.sendFile(Data("3 parts feldspar, 1 part ash".utf8), named: "ash-glaze.txt", mime: "text/plain", as: "m.file", to: roomId)
        for n in 1...40 { try await lou.send("test tile \(n) is fired", to: roomId) }
        try await lou.sendFile(pngOf(.systemTeal), named: "tiles.png", mime: "image/png", as: "m.image", to: roomId)
        try await lou.send("that is all", to: roomId)

        signIn(lab, me, "kai-secret-1")
        accept(room, saying: "that is all")
        let file = message("ash-glaze.txt")
        XCTAssertFalse(file.exists && inSight(file), "the file's message, far up")

        touch(app.buttons["room-title"], until: element("files-row"), "the room's info")
        let files = app.descendants(matching: .any).matching(identifier: "room-file")
        touch(element("files-row"), until: files.firstMatch, "the room's files")
        try await eventually("both files") { files.count == 2 }
        let shown = app.buttons.matching(identifier: "file-in-conversation")
        XCTAssertEqual(shown.count, 2, "a way to the conversation at the end of each")
        XCTAssertTrue(shown.element(boundBy: 1).label.contains("ash-glaze.txt"), shown.element(boundBy: 1).label)
        shot("files-to-conversation")
        // The older one: the info is left, and the conversation goes up to it.
        shown.element(boundBy: 1).tap()
        XCTAssertTrue(element("files-row").waitForNonExistence(timeout: 15), "the info left")
        XCTAssertTrue(file.waitForExistence(timeout: 60), "the file's message")
        try await eventually("in sight", seconds: 60) { self.inSight(file) }
        XCTAssertTrue(element("room-title").label.contains(room), element("room-title").label)
        XCTAssertTrue(element("looking").waitForNonExistence(timeout: 30), "found")
        shot("file-in-conversation")
    }

    /// Files laid ready above the box, with words, wait with their conversation while
    /// another is open, and are sent from there when it is come back to; nothing of them
    /// lies ready in the other. They wait over a new start of the app as well, until they are sent.
    func testFilesLaidReadyWaitWithTheirConversation() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "liv\(run)"
        try await lab.register(me, "liv-secret-1")
        let nia = try await lab.register("nia\(run)", "nia-secret-1", signedIn: true)
        let myId = "@\(me):\(nia.server)"
        let (kiln, shed) = ("Kiln \(run)", "Shed \(run)")
        let kilnId = try await nia.createRoom(named: kiln, invite: [myId])
        try await nia.send("in the kiln room", to: kilnId)
        let shedId = try await nia.createRoom(named: shed, invite: [myId])
        try await nia.send("in the shed", to: shedId)

        signIn(lab, me, "liv-secret-1")
        accept(shed, saying: "in the shed")
        back()
        accept(kiln, saying: "in the kiln room")

        // A photo laid ready, and words with it.
        touch(element("attach"), until: element("attach-pictures"), "what can be attached")
        element("attach-pictures").tap()
        let photo = app.images.matching(identifier: "PXGGridLayout-Info").firstMatch
        XCTAssertTrue(photo.waitForExistence(timeout: 30), "a photo in the picker")
        photo.tap()
        app.buttons["Done"].tap()
        let ready = element("picked")
        XCTAssertTrue(ready.waitForExistence(timeout: 30), "the photo, ready to go")
        let composer = element("composer")
        composer.tap()
        composer.typeText("the first firing")
        shot("laid-ready")

        // Another conversation: nothing lies ready there.
        back()
        touch(app.buttons["room \(shed)"], until: message("in the shed"), "the shed")
        XCTAssertTrue(composer.waitForExistence(timeout: 30), "its box")
        XCTAssertFalse(ready.exists, "nothing laid ready in the shed")
        XCTAssertEqual(composer.value as? String ?? "", "", "nor written")

        // Back to the first: the photo and the words wait there, and go together.
        back()
        touch(app.buttons["room \(kiln)"], until: message("in the kiln room"), "the kiln room again")
        XCTAssertTrue(ready.waitForExistence(timeout: 30), "the photo, still ready")
        XCTAssertEqual(composer.value as? String, "the first firing", "the words with it")
        shot("laid-ready-again")

        // A new start of the app: the photo is read back from what the device kept, in the
        // conversation that was open, and the words are with it. (A moment first for it to
        // be written: it is, on a queue of its own, as it is laid ready.)
        try await Task.sleep(for: .seconds(2))
        app.terminate()
        app.launchArguments = ["--mute"]
        app.launch()
        XCTAssertTrue(message("in the kiln room").waitForExistence(timeout: 60), "the kiln room, after a new start")
        XCTAssertTrue(ready.waitForExistence(timeout: 30), "the photo, ready after a new start")
        XCTAssertEqual(composer.value as? String, "the first firing", "the words with it, after a new start")
        shot("laid-ready-after-a-new-start")

        app.buttons["send"].tap()
        XCTAssertTrue(ready.waitForNonExistence(timeout: 30), "sent from the box")
        try await eventually("the photo at Nia, with the words", seconds: 60) {
            try await nia.events(in: kilnId).contains { event in
                let content = event["content"] as? [String: Any]
                return content?["msgtype"] as? String == "m.image" && content?["body"] as? String == "the first firing"
            }
        }
        let inShed = try await nia.events(in: shedId).filter { ($0["content"] as? [String: Any])?["msgtype"] as? String == "m.image" }
        XCTAssertTrue(inShed.isEmpty, "nothing sent in the shed")

        // Sent, it is no longer kept: after another new start nothing lies ready.
        try await Task.sleep(for: .seconds(2))
        app.terminate()
        app.launch()
        XCTAssertTrue(message("in the kiln room").waitForExistence(timeout: 60), "the kiln room, after another new start")
        XCTAssertTrue(composer.waitForExistence(timeout: 30), "its box")
        XCTAssertFalse(ready.waitForExistence(timeout: 5), "nothing ready once sent")
    }

    /// What is sent while a conversation is on screen but not open yet goes once it is open, in
    /// the order in which it was sent; also where the conversation was left meanwhile. The core
    /// shows what a room holds before it can be written in, and what was sent then was lost
    /// without a word.
    func testWhatIsSentWhileAConversationOpensGoesOnceItIsOpen() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "mia\(run)"
        try await lab.register(me, "mia-secret-1")
        let nia = try await lab.register("nia\(run)", "nia-secret-1", signedIn: true)
        let myId = "@\(me):\(nia.server)"
        let (kiln, shed) = ("Kiln \(run)", "Shed \(run)")
        let kilnId = try await nia.createRoom(named: kiln, invite: [myId])
        try await nia.send("in the kiln room", to: kilnId)
        let shedId = try await nia.createRoom(named: shed, invite: [myId])
        try await nia.send("in the shed", to: shedId)

        // Each conversation's timeline is at hand only long after its messages are shown.
        app.launchEnvironment["SMALTINO_TIMELINE_LATE"] = "15"
        signIn(lab, me, "mia-secret-1")
        accept(shed, saying: "in the shed")
        back()
        accept(kiln, saying: "in the kiln room")
        write("it is warm", in: "composer")
        app.buttons["send"].tap()
        write("and still warm", in: "composer")
        app.buttons["send"].tap()
        let before = try await nia.messages(in: kilnId)
        XCTAssertFalse(before.contains("it is warm"), "the conversation was open already, too soon for this test")
        // Left before it is open.
        back()
        touch(app.buttons["room \(shed)"], until: message("in the shed"), "the shed")
        try await eventually("both at Nia", seconds: 60) {
            let said = try await nia.messages(in: kilnId)
            return said.contains("it is warm") && said.contains("and still warm")
        }
        // (Newest first.)
        let said = try await nia.messages(in: kilnId).filter { $0.hasSuffix("warm") }
        XCTAssertEqual(said, ["and still warm", "it is warm"], "each once, in the order in which it was sent")
    }

    /// A conversation that could not be opened gives back what was sent in it meanwhile: it is
    /// in the box again, with what was written since, and goes once the conversation is opened.
    func testWhatWasSentInAConversationThatCannotBeOpenedIsInTheBoxAgain() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "mia\(run)"
        try await lab.register(me, "mia-secret-1")
        let nia = try await lab.register("nia\(run)", "nia-secret-1", signedIn: true)
        let kiln = "Kiln \(run)"
        let kilnId = try await nia.createRoom(named: kiln, invite: ["@\(me):\(nia.server)"])
        try await nia.send("in the kiln room", to: kilnId)

        app.launchEnvironment["SMALTINO_TIMELINE_LATE"] = "15"
        app.launchEnvironment["SMALTINO_TIMELINE_FAILS"] = "1"
        signIn(lab, me, "mia-secret-1")
        accept(kiln, saying: "in the kiln room")
        write("it is warm", in: "composer")
        app.buttons["send"].tap()
        write("and still warm", in: "composer")
        app.buttons["send"].tap()
        write("half a thought", in: "composer")
        let composer = element("composer")
        XCTAssertEqual(composer.value as? String, "half a thought", "the box, before the conversation could not be opened")
        XCTAssertTrue(showing("Could not open the conversation").waitForExistence(timeout: 60), "said")
        // (One after another, as each was sent.)
        try await eventually("all of it in the box") { composer.value as? String == "it is warm\nand still warm\nhalf a thought" }
        // (Once it has faded in.)
        let again = app.buttons["Try again"]
        XCTAssertTrue(again.waitForExistence(timeout: 10), "the way to try again")
        try await Task.sleep(for: .seconds(2))
        shot("not-opened")
        // (Where it is seen: with the keyboard up, XCTest says that it cannot be touched, and
        // `tap()` misses it; a finger does not.)
        again.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5)).tap()
        XCTAssertTrue(again.waitForNonExistence(timeout: 15), "tried again")
        XCTAssertEqual(composer.value as? String, "it is warm\nand still warm\nhalf a thought", "the box, still with all of it")
        shot("not-opened-given-back")
        let send = app.buttons["send"]
        try await eventually("the way to send") { send.isHittable }
        send.tap()
        try await eventually("all of it at Nia", seconds: 60) {
            try await nia.messages(in: kilnId).contains("it is warm\nand still warm\nhalf a thought")
        }
        let count = try await nia.messages(in: kilnId).filter { $0.contains("it is warm") }.count
        XCTAssertEqual(count, 1, "once")
    }

    /// Someone else's status: under the name of the conversation of two with them, and on
    /// their page; as it changes, and gone when they take it away.
    func testOthersStatusesAreShown() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "ona\(run)"
        try await lab.register(me, "ona-secret-1")
        let pia = try await lab.register("pia\(run)", "pia-secret-1", signedIn: true)
        let myId = "@\(me):\(pia.server)"
        // Pia, on the app's own core, sets hers; and writes to Ona.
        let piaHere = try await Peer.signIn(lab, "pia\(run)", "pia-secret-1")
        try await piaHere.client.setStatus(status: Status(emoji: "🌴", text: "On holiday"))
        let talkId = try await pia.createDirect(with: myId)
        try await pia.send("back on the 23rd", to: talkId)

        signIn(lab, me, "ona-secret-1")
        // (The conversation of two goes by her name, as her server gives it.)
        expandSection("Invites")
        let invitation = app.buttons.matching(NSPredicate(format: "identifier BEGINSWITH 'accept ' AND identifier CONTAINS %@", "pia\(run)")).firstMatch
        XCTAssertTrue(invitation.waitForExistence(timeout: 60), "Pia's invitation to talk")
        tap(invitation, until: message("back on the 23rd"), "the conversation of two")
        let title = element("room-title")
        try await eventually("her status under the conversation's name") { title.label.contains("🌴 On holiday") }
        shot("status-in-title")

        // Her page, from the conversation's info: no picture stands beside what she wrote.
        touch(title, until: element("direct-person"), "the conversation's info")
        touch(element("direct-person"), until: element("person-name"), "her page")
        let status = element("person-status")
        XCTAssertTrue(status.waitForExistence(timeout: 30), "her status on her page")
        XCTAssertEqual(status.label, "🌴 On holiday")
        shot("status-on-page")
        // Changed: shown as it changes (where the server tells), else within a minute.
        try await piaHere.client.setStatus(status: Status(emoji: "🏠", text: "Working from home"))
        try await eventually("her new status on her page", seconds: 100) {
            status.exists && status.label == "🏠 Working from home"
        }
        back()
        XCTAssertTrue(element("direct-person").waitForExistence(timeout: 30), "the info again")
        back()
        XCTAssertTrue(element("composer").waitForExistence(timeout: 30), "the conversation again")
        try await eventually("and under the conversation's name", seconds: 100) { title.label.contains("🏠 Working from home") }
        // Taken away: nothing in its place.
        try await piaHere.client.setStatus(status: nil)
        try await eventually("no status under the name", seconds: 100) {
            !title.label.contains("Working from home") && !title.label.contains("🏠")
        }
        touch(title, until: element("direct-person"), "the info once more")
        touch(element("direct-person"), until: element("person-name"), "her page again")
        XCTAssertFalse(status.waitForExistence(timeout: 5), "without a status")
        back()
        XCTAssertTrue(element("direct-person").waitForExistence(timeout: 30), "the info after it")
        back()
        XCTAssertTrue(element("composer").waitForExistence(timeout: 30), "the conversation after it")

        // The conversation's name leads to its info, as a room's does:
        // the two of them among its people, and no settings, which a room of more has.
        touch(app.buttons["room-title"], until: element("people-row"), "the conversation's info, from its name")
        XCTAssertTrue(showing("People (2)").waitForExistence(timeout: 30), "the two of them")
        XCTAssertFalse(element("room-settings").exists, "no settings in a conversation of two")
        back()
        XCTAssertTrue(element("composer").waitForExistence(timeout: 30), "the conversation again")
    }

    /// Asking to join a room that lets in those who ask: from "Join a room", with why; it
    /// stands as asked for, in the list and opened, and is withdrawn from there. Asked again
    /// from a link, and let in: the invitation stands in its place (opened, as from the
    /// list), and accepted, the room opens.
    func testAskingToJoinStandsAsAskedForAndIsWithdrawnOrLetIn() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "ria\(run)"
        try await lab.register(me, "ria-secret-1")
        let ole = try await lab.register("ole\(run)", "ole-secret-1", signedIn: true)
        let myId = "@\(me):\(ole.server)"
        let (room, lobby) = ("Members only \(run)", "Lobby \(run)")
        let address = "#members-\(run):\(ole.server)"
        let roomId = try await ole.createAskingRoom(named: room, alias: "members-\(run)")
        try await ole.send("welcome, those let in", to: roomId)
        let lobbyId = try await ole.createRoom(named: lobby, invite: [myId])
        let link = "https://matrix.to/#/%23members-\(run):\(ole.server)"
        try await ole.send(link, to: lobbyId)

        signIn(lab, me, "ria-secret-1")
        // From "Join a room", by its address: what it is, and the asking, with why.
        touch(app.buttons["start"], until: element("start-join"), "what can be started")
        element("start-join").tap()
        write(address, in: "join-sought")
        let preview = element("room-preview")
        XCTAssertTrue(preview.waitForExistence(timeout: 30), "what the room is")
        try await eventually("who may join") { preview.label.contains("Only those who ask and are let in can join.") }
        let ask = app.buttons["ask-to-join"]
        XCTAssertTrue(ask.waitForExistence(timeout: 30), "the way to ask")
        write("I throw on Tuesdays", in: "knock-reason")
        ask.tap()

        // It stands as asked for, with the way to withdraw.
        let asked = element("asked-to-join")
        XCTAssertTrue(asked.waitForExistence(timeout: 60), "the room, as asked for")
        XCTAssertTrue(asked.label.contains(room), asked.label)
        try await eventually("asked, with why, at the server") {
            try await ole.membership(of: myId, in: roomId) == ("knock", "I throw on Tuesdays")
        }
        XCTAssertFalse(element("composer").exists, "nothing to write in before she is let in")
        shot("asked-to-join")
        back()
        let row = app.buttons["room \(room)"]
        XCTAssertTrue(row.waitForExistence(timeout: 30), "the room in the list")
        try await eventually("said to be asked for") { row.label.contains("Asked to join") }
        shot("asked-in-list")
        touch(row, until: asked, "the room, as asked for, from the list")
        let withdraw = app.buttons["withdraw-request"]
        XCTAssertTrue(withdraw.waitForExistence(timeout: 30), "the way to withdraw")
        // (Plain: one can ask again. Not danger.)
        notRed(withdraw, "withdrawing the request")
        withdraw.tap()
        try await eventually("withdrawn, at the server") { try await ole.membership(of: myId, in: roomId).0 == "leave" }
        XCTAssertTrue(asked.waitForNonExistence(timeout: 30), "back from the room")
        XCTAssertTrue(row.waitForNonExistence(timeout: 30), "no longer in the list")

        // Asked again, from a link to it; and let in.
        accept(lobby, saying: link)
        let join = app.buttons["link-join"]
        touchLink(message(link), "the question before asking") { join.exists }
        try await eventually("the asking, not the joining") { join.label == "Ask to join" }
        write("Tuesdays, still", in: "knock-reason")
        join.tap()
        XCTAssertTrue(asked.waitForExistence(timeout: 60), "the room, as asked for again")
        try await eventually("asked again, at the server") {
            try await ole.membership(of: myId, in: roomId) == ("knock", "Tuesdays, still")
        }
        try await ole.invite(myId, to: roomId)
        // (The invitation opened, as one from the list is: what the room is, who invited.)
        let taken = app.buttons["invitation-accept"]
        XCTAssertTrue(taken.waitForExistence(timeout: 60), "let in: the invitation, in its place")
        XCTAssertTrue(element("invitation-view").exists, "the invitation, opened in its place")
        shot("let-in")
        taken.tap()
        XCTAssertTrue(message("welcome, those let in").waitForExistence(timeout: 60), "the room, joined")
        XCTAssertTrue(element("composer").waitForExistence(timeout: 30), "and written in")
        try await eventually("in the room, at the server") { try await ole.joined(in: roomId).contains(myId) }
    }

    /// The rule that anyone may ask, set in the room's settings; those who ask are told of
    /// in a bar over the conversation, for her who may let them in; one let in, one refused
    /// with why.
    func testThoseWhoAskAreLetInOrRefused() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "sam\(run)"
        try await lab.register(me, "sam-secret-1")
        let ada = try await lab.register("ada\(run)", "ada-secret-1", signedIn: true)
        let bo = try await lab.register("bo\(run)", "bo-secret-1", signedIn: true)
        let cy = try await lab.register("cy\(run)", "cy-secret-1", signedIn: true)
        let myId = "@\(me):\(ada.server)"
        let room = "Pottery club \(run)"
        let roomId = try await ada.createRoom(named: room, invite: [myId])
        try await ada.promote(myId, in: roomId)
        try await ada.send("the club is yours to run too", to: roomId)

        signIn(lab, me, "sam-secret-1")
        accept(room, saying: "the club is yours to run too")
        // The rule, in the room's settings.
        touch(app.buttons["room-title"], until: element("room-settings"), "the room's info")
        touch(element("room-settings"), until: element("joining-asking"), "the room's settings")
        element("joining-asking").tap()
        chosen(element("joining-asking"), "anyone may ask, chosen")
        try await eventually("the rule, at the server") {
            try await ada.state("m.room.join_rules", in: roomId)?["join_rule"] as? String == "knock"
        }
        shot("rule-asking")
        back()
        back()
        XCTAssertTrue(element("composer").waitForExistence(timeout: 30), "the conversation again")

        // Two ask, with why: a bar over the conversation says so.
        try await bo.knock(on: roomId, saying: "I bring my own clay")
        try await cy.knock(on: roomId, saying: "free tea, I heard")
        let bar = element("join-requests")
        XCTAssertTrue(bar.waitForExistence(timeout: 60), "who ask, over the conversation")
        try await eventually("both of them") { self.showing("2 people ask to join").exists }
        shot("join-requests")
        tap(app.buttons["join-requests-view"], until: app.navigationBars["Asking to join"], "who ask, and why")
        XCTAssertTrue(showing("“I bring my own clay”").waitForExistence(timeout: 30), "why Bo asks")
        XCTAssertTrue(showing("“free tea, I heard”").exists, "why Cy asks")
        shot("join-requests-list")

        // Bo, let in: invited, at the server.
        let letIn = app.buttons.matching(NSPredicate(format: "identifier == 'let-in' AND label == %@", "Let bo\(run) in")).firstMatch
        XCTAssertTrue(letIn.waitForExistence(timeout: 30), "the way to let Bo in")
        letIn.tap()
        try await eventually("Bo let in") { try await ada.membership(of: bo.userId, in: roomId).0 == "invite" }
        XCTAssertTrue(showing("“I bring my own clay”").waitForNonExistence(timeout: 30), "Bo asks no more")
        // Cy, refused, with why: out again, with that why, at the server.
        let refuse = app.buttons.matching(NSPredicate(format: "identifier == 'refuse' AND label == %@", "Refuse cy\(run)")).firstMatch
        XCTAssertTrue(refuse.waitForExistence(timeout: 30), "the way to refuse Cy")
        refuse.tap()
        write("full until the spring", in: "refuse-why")
        shot("refusing")
        // (Red words, never a red ground: as every answer that refuses or takes away.)
        redWords(app.buttons["refuse-confirm"], "refusing, asked in place")
        app.buttons["refuse-confirm"].tap()
        try await eventually("Cy refused, with why") {
            try await ada.membership(of: cy.userId, in: roomId) == ("leave", "full until the spring")
        }
        // Nobody asks any more: the list and the bar are gone.
        XCTAssertTrue(app.navigationBars["Asking to join"].waitForNonExistence(timeout: 30), "the list gone")
        XCTAssertTrue(bar.waitForNonExistence(timeout: 30), "the bar gone")
    }

    /// Cy asks in two rooms for different reasons. Leave and return as the rooms
    /// open, then change the requests in one while looking at the other.
    func testRequestsStayWithTheirRoomWhenSwitchingBackAndForth() async throws {
        let lab = try Lab()
        let run = Lab.run
        let sam = try await lab.register("sam\(run)", "sam-secret-1", signedIn: true)
        let bo = try await lab.register("bo\(run)", "bo-secret-1", signedIn: true)
        let cy = try await lab.register("cy\(run)", "cy-secret-1", signedIn: true)
        let kiln = "Kiln \(run)"
        let wheel = "Wheel \(run)"
        let kilnId = try await sam.createAskingRoom(named: kiln, alias: "kiln-\(run)")
        let wheelId = try await sam.createAskingRoom(named: wheel, alias: "wheel-\(run)")
        try await sam.send("kiln times", to: kilnId)
        try await sam.send("wheel times", to: wheelId)
        try await bo.knock(on: kilnId, saying: "for my cups")

        signIn(lab, "sam\(run)", "sam-secret-1")
        let bar = element("join-requests")
        let view = app.buttons["join-requests-view"]
        let sheet = app.navigationBars["Asking to join"]
        let answers = app.buttons.matching(identifier: "let-in")
        func open(_ room: String, saying words: String) {
            touch(app.buttons["room \(room)"], until: message(words), "the conversation in \(room)")
            XCTAssertTrue(app.buttons["room-title"].waitForExistence(timeout: 30))
        }
        open(kiln, saying: "kiln times")
        XCTAssertTrue(showing("1 person asks to join").waitForExistence(timeout: 60))
        // On the next two visits, go back without waiting for either banner.
        back()
        open(wheel, saying: "wheel times")
        back()
        open(kiln, saying: "kiln times")
        back()
        open(wheel, saying: "wheel times")

        // A second request in Kiln while Wheel has none. Wait for a later message
        // in Wheel to arrive before checking the empty state.
        try await cy.knock(on: kilnId, saying: "to fire a bowl")
        try await sam.send("the wheel is free", to: wheelId)
        XCTAssertTrue(message("the wheel is free").waitForExistence(timeout: 60))
        XCTAssertFalse(bar.exists || view.exists, "neither Kiln request belongs in Wheel")
        shot("join-switch-empty")

        func onlyCy(_ reason: String, without other: String) async throws {
            try await eventually("only Cy, with the reason for this room") {
                sheet.exists && answers.count == 1 && answers.firstMatch.label == "Let cy\(run) in"
                    && answers.firstMatch.isHittable && self.showing("“\(reason)”").exists
                    && !self.showing("“\(other)”").exists && !self.showing("“for my cups”").exists
            }
        }
        try await cy.knock(on: wheelId, saying: "to throw a plate")
        XCTAssertTrue(showing("1 person asks to join").waitForExistence(timeout: 60))
        touch(view, until: sheet, "who asks in Wheel")
        try await onlyCy("to throw a plate", without: "to fire a bowl")
        shot("join-switch-wheel")
        answers.firstMatch.tap()
        try await eventually("Cy invited in Wheel") { try await sam.membership(of: cy.userId, in: wheelId).0 == "invite" }
        XCTAssertTrue(sheet.waitForNonExistence(timeout: 30))
        XCTAssertTrue(bar.waitForNonExistence(timeout: 30))
        let stillAsking = try await sam.membership(of: cy.userId, in: kilnId)
        XCTAssertTrue(stillAsking == ("knock", "to fire a bowl"))

        back()
        open(kiln, saying: "kiln times")
        XCTAssertTrue(showing("2 people ask to join").waitForExistence(timeout: 60))
        touch(view, until: sheet, "who asks in Kiln")
        try await eventually("both reasons in Kiln") {
            answers.count == 2 && self.showing("“for my cups”").exists && self.showing("“to fire a bowl”").exists
        }
        XCTAssertFalse(showing("“to throw a plate”").exists)
        shot("join-switch-kiln")
        // Another device lets Bo in while this list stays open.
        try await sam.invite(bo.userId, to: kilnId)
        try await onlyCy("to fire a bowl", without: "to throw a plate")
        shot("join-switch-kiln-updated")
        answers.firstMatch.tap()
        try await eventually("both invited in Kiln") {
            let invited = try await sam.invited(in: kilnId)
            return Set(invited) == [bo.userId, cy.userId]
        }
        XCTAssertTrue(sheet.waitForNonExistence(timeout: 30))
        XCTAssertTrue(bar.waitForNonExistence(timeout: 30))
        let wheelInvites = try await sam.invited(in: wheelId)
        XCTAssertEqual(wheelInvites, [cy.userId])
    }

    /// A room that was upgraded is one room in the list: the new one, which continues the
    /// old.
    func testAnUpgradedRoomIsListedOnce() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "ole\(run)"
        try await lab.register(me, "ole-secret-1")
        let pat = try await lab.register("pat\(run)", "pat-secret-1", signedIn: true)
        let myId = "@\(me):\(pat.server)"
        let room = "Old shed \(run)"
        let roomId = try await pat.createOldRoom(named: room, invite: [myId])
        try await pat.promote(myId, in: roomId)
        try await pat.send("said in the old room", to: roomId)

        signIn(lab, me, "ole-secret-1")
        accept(room, saying: "said in the old room")
        let rows = app.buttons.matching(identifier: "room \(room)")
        touch(app.buttons["room-title"], until: element("room-settings"), "the room's info")
        touch(element("room-settings"), until: element("joining-invited"), "the room's settings")
        app.swipeUp()
        let upgrade = app.alerts.buttons["Upgrade"]
        touch(element("upgrade-room"), until: upgrade, "the question before upgrading", timeout: 10)
        upgrade.tap()
        XCTAssertTrue(element("continues").waitForExistence(timeout: 60), "the new room")
        try await eventually("the old room says where it went") {
            try await pat.state("m.room.tombstone", in: roomId)?["replacement_room"] is String
        }

        // In the list: one room by that name, the new one.
        back()
        XCTAssertTrue(app.buttons["start"].waitForExistence(timeout: 30), "the list")
        try await eventually("one room by that name") { rows.count == 1 }
        // (And so it stays, once the list has heard all of it.)
        try await Task.sleep(for: .seconds(3))
        XCTAssertEqual(rows.count, 1, "the old room is not listed beside the new")
        shot("upgraded-in-list")
        touch(rows.firstMatch, until: element("continues"), "the new room, from the list")
        XCTAssertTrue(element("composer").waitForExistence(timeout: 30), "where the conversation goes on")
        XCTAssertFalse(element("follow-upgrade").exists, "not the old room")
    }

    /// A poll asked with `/poll` in the box: the question and its answers between bars. It is
    /// a poll at the server and here, to be voted in; with too few answers, it is refused and
    /// the words are back in the box.
    func testAPollIsAskedWithTheCommand() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "pam\(run)"
        try await lab.register(me, "pam-secret-1")
        let yke = try await lab.register("yke\(run)", "yke-secret-1", signedIn: true)
        let myId = "@\(me):\(yke.server)"
        let room = "Glaze vote \(run)"
        let roomId = try await yke.createRoom(named: room, invite: [myId])
        try await yke.send("which glaze for the jugs?", to: roomId)

        signIn(lab, me, "pam-secret-1")
        accept(room, saying: "which glaze for the jugs?")
        let composer = element("composer")
        func command(_ words: String) {
            composer.tap()
            composer.typeText(words)
            app.buttons["send"].tap()
        }

        // Too few answers: refused, and the words are back.
        command("/poll Jugs? | celadon")
        try await eventually("the words back in the box") { composer.value as? String == "/poll Jugs? | celadon" }
        composer.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: "/poll Jugs? | celadon".count))

        // A question and three answers: a poll.
        command("/poll Which glaze for the jugs? | celadon | tenmoku | shino")
        let tenmoku = element("vote tenmoku")
        XCTAssertTrue(tenmoku.waitForExistence(timeout: 30), "the poll in the conversation")
        XCTAssertTrue(showing("Which glaze for the jugs?").exists, "its question")
        XCTAssertTrue(element("vote celadon").exists && element("vote shino").exists, "its answers")
        try await eventually("the box empty") { (composer.value as? String ?? "").isEmpty }
        shot("poll-command")
        var poll = ""
        try await eventually("the poll at Yke") {
            guard let found = try await yke.events(in: roomId).first(where: {
                ($0["type"] as? String)?.hasSuffix("poll.start") == true && $0["sender"] as? String == myId
            }), let start = (found["content"] as? [String: Any])?["org.matrix.msc3381.poll.start"] as? [String: Any] else { return false }
            XCTAssertEqual((start["question"] as? [String: Any])?["org.matrix.msc1767.text"] as? String, "Which glaze for the jugs?")
            XCTAssertEqual((start["answers"] as? [[String: Any]])?.compactMap { $0["org.matrix.msc1767.text"] as? String },
                           ["celadon", "tenmoku", "shino"])
            XCTAssertEqual(start["max_selections"] as? Int, 1, "one answer each")
            poll = found["event_id"] as! String
            return true
        }
        let said = try await yke.messages(in: roomId)
        XCTAssertFalse(said.contains { $0.hasPrefix("/poll") }, "no command said as words: \(said)")

        // Voted in, here: Yke's side has the vote.
        tenmoku.tap()
        try await eventually("the vote, counted") { self.element("poll-state").label == "1 person voted." }
        try await eventually("the vote at Yke") {
            try await yke.events(in: roomId).contains { event in
                guard (event["type"] as? String)?.hasSuffix("poll.response") == true, event["sender"] as? String == myId,
                      let content = event["content"] as? [String: Any],
                      (content["m.relates_to"] as? [String: Any])?["event_id"] as? String == poll else { return false }
                let response = content["org.matrix.msc3381.poll.response"] as? [String: Any]
                return (response?["answers"] as? [String])?.count == 1
            }
        }
    }

    // MARK: Helpers

    /// Touches the link that `said` is (a message that is a link and nothing else, or ends
    /// in one: its middle, else further along), until it `led` where it leads.
    private func touchLink(_ said: XCUIElement, _ what: String, patience: TimeInterval = 10, until led: () -> Bool) {
        XCTAssertTrue(said.waitForExistence(timeout: 30), "the message with the link")
        for spot in [CGVector(dx: 0.5, dy: 0.5), CGVector(dx: 0.8, dy: 0.5), CGVector(dx: 0.5, dy: 0.7)] {
            notNowToSavingThePassword(seconds: 0)
            guard said.exists, said.isHittable else { break }
            said.coordinate(withNormalizedOffset: spot).tap()
            let until = Date().addingTimeInterval(patience)
            while Date() < until {
                if led() { return }
                Thread.sleep(forTimeInterval: 0.3)
            }
        }
        let until = Date().addingTimeInterval(patience)
        while Date() < until && !led() { Thread.sleep(forTimeInterval: 0.3) }
        XCTAssertTrue(led(), what)
    }
}

private extension Someone {
    /// Says something in the thread under the message `root`, as a client that knows
    /// threads does; gives its event ID.
    @discardableResult
    func sayInThreadOf(_ root: String, _ text: String, in roomId: String) async throws -> String {
        let room = roomId.addingPercentEncoding(withAllowedCharacters: .alphanumerics)!
        let answer = try await lab.call("PUT", "/_matrix/client/v3/rooms/\(room)/send/m.room.message/\(UUID().uuidString)", [
            "msgtype": "m.text", "body": text,
            "m.relates_to": ["rel_type": "m.thread", "event_id": root, "is_falling_back": true, "m.in_reply_to": ["event_id": root]],
        ], token: token)
        return answer["event_id"] as! String
    }

    /// Makes a room that anyone may ask to join and someone in it lets them in, at the
    /// address `#alias:server`.
    func createAskingRoom(named name: String, alias: String) async throws -> String {
        let answer = try await lab.call("POST", "/_matrix/client/v3/createRoom", [
            "name": name, "preset": "private_chat", "room_alias_name": alias,
            "initial_state": [["type": "m.room.join_rules", "state_key": "", "content": ["join_rule": "knock"]]],
        ], token: token)
        return answer["room_id"] as! String
    }

    /// Asks to join a room, with why.
    func knock(on roomId: String, saying reason: String) async throws {
        let room = roomId.addingPercentEncoding(withAllowedCharacters: .alphanumerics)!
        _ = try await lab.call("POST", "/_matrix/client/v3/knock/\(room)", ["reason": reason], token: token)
    }
}
