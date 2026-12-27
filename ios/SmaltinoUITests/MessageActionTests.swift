import XCTest

/// What can be done with a message beyond answering it: sending it on, alone or with
/// others; a link to it; reporting it; its earlier versions; pinning; who has read it; one
/// that was not sent; and links to rooms and messages, followed in the app. Each as the
/// server has it afterwards. As Android's ChatTest and the web's chat.spec.ts have them.
final class MessageActionTests: RoomTest {
    /// The system sheet can be put away without choosing a destination. Copy
    /// the very same link into the composer and check it without sending it.
    func testSharingAPersonGivesOnlyTheirMatrixLink() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = try await lab.register("sia\(run)", "sia-secret-1", signedIn: true)
        let rex = try await lab.register("rex\(run)", "rex-secret-1", signedIn: true)
        let room = "Clay links \(run)"
        let roomId = try await rex.createRoom(named: room, invite: [me.userId])
        try await me.join(roomId)
        try await rex.send("first firing", to: roomId)
        // A link in the room can name someone who never joined. The slash is
        // part of this address and the literal %2F must survive one decoding.
        let escaped = "kiln%2Bblue%2Fclay%252F\(run):\(rex.server)"
        // Follow a shared URL as plain text, then copy it without the routing hint.
        let words = "https://matrix.to/#/@\(escaped)?via=\(rex.server)"
        try await rex.send(words, to: roomId)

        signIn(lab, "sia\(run)", "sia-secret-1")
        touch(app.buttons["room \(room)"], until: message(words), "the conversation")
        touchSender(of: "first firing")
        let person = element("person-id"), share = element("person-share"), copy = element("person-copy-link")
        XCTAssertTrue(share.waitForExistence(timeout: 30))
        XCTAssertEqual(person.label, rex.userId)
        XCTAssertEqual(share.label, "Share")
        XCTAssertEqual(copy.label, "Copy link")
        XCTAssertTrue(share.isHittable && copy.isHittable)
        shot("person-share")
        share.tap()
        let sheet = app.otherElements["ActivityListView"]
        XCTAssertTrue(sheet.waitForExistence(timeout: 30), "the system sheet")
        shot("person-share-sheet")
        let close = app.buttons.matching(NSPredicate(
            format: "label == 'Close' AND identifier != 'person-close'")).firstMatch
        if close.exists && close.isHittable {
            close.tap()
        } else {
            // This popover hangs from the top toolbar. Tap the empty area below
            // it, away from the link preview and the suggested destinations.
            app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.85)).tap()
        }
        XCTAssertTrue(sheet.waitForNonExistence(timeout: 30), "the profile share sheet closed")
        XCTAssertEqual(person.label, rex.userId, "still on the same page")
        func checkCopied(_ link: String) {
            copy.tap()
            XCTAssertTrue(element("person-link-copied").waitForExistence(timeout: 10))
            element("person-close").tap()
            XCTAssertTrue(person.waitForNonExistence(timeout: 15))
            XCTAssertEqual(pasted(), link)
        }
        checkCopied("https://matrix.to/#/\(rex.userId)")

        follow(message(words), "the address in the link") { person.exists }
        XCTAssertEqual(person.label, "@kiln+blue/clay%2F\(run):\(rex.server)")
        checkCopied("https://matrix.to/#/@\(escaped)")
    }

    /// A message sent on to another conversation; then several chosen and sent on together,
    /// in the order they were said.
    func testAMessageIsSentOnAndSeveralTogether() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = try await lab.register("ana\(run)", "ana-secret-1", signedIn: true)
        let ben = try await lab.register("ben\(run)", "ben-secret-1", signedIn: true)
        let (kiln, notes) = ("Kiln \(run)", "Notes \(run)")
        let kilnId = try await ben.createRoom(named: kiln, invite: [me.userId])
        let notesId = try await ben.createRoom(named: notes, invite: [me.userId])
        try await me.join(kilnId)
        try await me.join(notesId)
        for words in ["the first glaze", "the second glaze", "the third glaze"] { try await ben.send(words, to: kilnId) }

        signIn(lab, "ana\(run)", "ana-secret-1")
        touch(app.buttons["room \(kiln)"], until: message("the third glaze"), "the conversation")

        // One message, from what can be done with it: to a conversation picked from the
        // others she is in, where it is a message of her own.
        press(message("the second glaze"), until: element("action-forward"), "sending on offered")
        shot("actions")
        element("action-forward").tap()
        let there = element("forward-to \(notes)")
        XCTAssertTrue(there.waitForExistence(timeout: 15), "the conversations to send it on to")
        XCTAssertFalse(element("forward-to \(kiln)").exists, "the one it is in is not among them")
        shot("forward-to")
        there.tap()
        tap(element("send-to"), until: showing("Forwarded to \(notes)."), "sent on, once it is ticked")
        XCTAssertTrue(showing("Forwarded to \(notes).").waitForExistence(timeout: 30), "word that it was sent on")
        shot("forwarded")
        try await eventually("the message in the other room, as her own") {
            try await ben.events(in: notesId).contains { said($0) == "the second glaze" && $0["sender"] as? String == me.userId }
        }

        // Several: the third first, from what can be done with it; then others with a touch.
        press(message("the third glaze"), until: element("action-select"), "choosing offered")
        element("action-select").tap()
        XCTAssertTrue(element("choosing-bar").waitForExistence(timeout: 15), "the bar of what is chosen")
        XCTAssertTrue(showing("1 message chosen").waitForExistence(timeout: 10), "one chosen")
        XCTAssertFalse(element("composer").exists, "no box meanwhile")
        // A mark by each message, and by nothing else: not by who joined.
        XCTAssertEqual(app.buttons.matching(identifier: "choose").count, 3, "a mark by each message")
        choose("the first glaze").tap()
        XCTAssertTrue(showing("2 messages chosen").waitForExistence(timeout: 10), "two chosen")
        // One chosen by mistake is let go of with another touch.
        choose("the second glaze").tap()
        XCTAssertTrue(showing("3 messages chosen").waitForExistence(timeout: 10), "three chosen")
        choose("the second glaze").tap()
        XCTAssertTrue(showing("2 messages chosen").waitForExistence(timeout: 10), "two again")
        XCTAssertEqual(choose("the first glaze").value as? String, "Chosen")
        XCTAssertEqual(choose("the second glaze").value as? String, "Not chosen")
        shot("choosing")
        app.buttons["forward-chosen"].tap()
        XCTAssertTrue(there.waitForExistence(timeout: 15), "where to")
        there.tap()
        write("my own glaze", in: "forward-words")
        XCTAssertTrue(app.buttons.matching(NSPredicate(format: "identifier == 'send-to' AND label == 'Forward to 1 conversation'"))
            .firstMatch.waitForExistence(timeout: 10), "how many, on the way to send")
        element("send-to").tap()
        XCTAssertTrue(showing("2 forwarded to \(notes).").waitForExistence(timeout: 30), "word that they were sent on")
        XCTAssertTrue(element("composer").waitForExistence(timeout: 15), "the box again")
        XCTAssertFalse(app.buttons.matching(identifier: "choose").firstMatch.exists, "no marks any more")
        // There, in the order they were said, after the words written with them.
        try await eventually("both in the other room, the first before the third") {
            // (Newest first.)
            let sent = try await ben.events(in: notesId).filter { $0["sender"] as? String == me.userId }.compactMap(said)
            guard let third = sent.firstIndex(of: "the third glaze"), let first = sent.firstIndex(of: "the first glaze") else { return false }
            XCTAssertLessThan(third, first, "the third was sent on after the first: \(sent)")
            XCTAssertEqual(sent.firstIndex(of: "my own glaze"), first + 1, "the words just before the first: \(sent)")
            return true
        }

        // Choosing is given up with "Cancel".
        press(message("the first glaze"), until: element("action-select"), "choosing offered again")
        element("action-select").tap()
        XCTAssertTrue(element("choosing-bar").waitForExistence(timeout: 15), "the bar again")
        app.buttons["choosing-cancel"].tap()
        XCTAssertTrue(element("composer").waitForExistence(timeout: 15), "the box, after giving it up")
    }

    /// Where a message or a picture's caption is shown or named without its formatting, it is
    /// by the words the core gives for it: neither the Markdown it was typed in, nor what a
    /// spoiler hides. Over the box as it is answered, as the mark that chooses it, and as what
    /// a picture by itself is called. Copying and correcting take what makes the same message
    /// again. As on Android and the web.
    func testNeitherMarkdownNorASpoilerStandsForAMessage() async throws {
        continueAfterFailure = true
        let lab = try Lab()
        let run = Lab.run
        let me = try await lab.register("ivo\(run)", "ivo-secret-1", signedIn: true)
        let jop = try await lab.register("jop\(run)", "jop-secret-1", signedIn: true)
        let room = "Ending \(run)"
        let roomId = try await jop.createRoom(named: room, invite: [me.userId])
        try await me.join(roomId)
        // (Somewhere to send a message on to: choosing is offered with that.)
        _ = try await me.createRoom(named: "Notes \(run)", invite: [])
        try await jop.send("run `kiln --cone 6`, **then** wait",
                           html: "run <code>kiln --cone 6</code>, <strong>then</strong> wait", to: roomId)
        try await jop.send("it ends well: the red pot survives",
                           html: "it ends well: <span data-mx-spoiler>the red pot survives</span>", to: roomId)
        try await jop.sendFile(pngOf(.orange, width: 64, height: 48), named: "shelf.png", mime: "image/png", as: "m.image", info: ["w": 64, "h": 48],
                               caption: (words: "the **top** shelf", html: "the <strong>top</strong> shelf", mentioning: []), to: roomId)
        try await jop.sendFile(pngOf(.red, width: 64, height: 48), named: "pot.png", mime: "image/png", as: "m.image", info: ["w": 64, "h": 48],
                               caption: (words: "look: the pot is red",
                                         html: "look: <span data-mx-spoiler=\"colour\">the pot is red</span>", mentioning: []), to: roomId)
        let typed = "mine: **the lid** cracked"
        try await me.send(typed, html: "mine: <span data-mx-spoiler><strong>the lid</strong> cracked</span>", to: roomId)

        signIn(lab, "ivo\(run)", "ivo-secret-1")
        touch(app.buttons["room \(room)"], until: message("mine:"), "the conversation")

        // Over the box, as each is answered.
        for (some, words) in [("kiln --cone 6", "run kiln --cone 6, then wait"), ("it ends well", "Message with a spoiler"),
                              ("shelf", "the top shelf"), ("look:", "Message with a spoiler (colour)")] {
            press(message(some), until: element("action-reply"), "what can be done with \(some)")
            element("action-reply").tap()
            let card = element("drafting")
            XCTAssertTrue(card.waitForExistence(timeout: 15), "answering \(some)")
            XCTAssertEqual(card.label, "Replying to jop\(run): \(words)")
            if some == "look:" { shot("plain-words-answering") }
            element("draft-cancel").tap()
            XCTAssertTrue(card.waitForNonExistence(timeout: 10), "no longer answering")
        }

        // The marks that choose them, as they are read out.
        press(message("it ends well"), until: element("action-select"), "choosing offered")
        element("action-select").tap()
        XCTAssertTrue(element("choosing-bar").waitForExistence(timeout: 15), "the bar of what is chosen")
        let marks = app.buttons.matching(identifier: "choose").allElementsBoundByIndex.sorted { $0.frame.minY < $1.frame.minY }.map(\.label)
        XCTAssertEqual(marks, ["run kiln --cone 6, then wait", "Message with a spoiler", "the top shelf", "Message with a spoiler (colour)", "Message with a spoiler"].map { "Choose: \($0)" })
        app.buttons["choosing-cancel"].tap()
        XCTAssertTrue(element("composer").waitForExistence(timeout: 15), "the box again")

        // One's own is corrected and copied with the marks that say what is hidden, also where
        // the app that sent it had it in the plain text as any other words.
        let marked = "mine: ||**the lid** cracked||"
        press(message("mine:"), until: element("action-edit"), "correcting offered")
        element("action-edit").tap()
        composerHolds(marked, "what is corrected, with its marks")
        element("draft-cancel").tap()
        composerHolds("", "nothing to correct any more")
        press(message("mine:"), until: element("action-copy"), "copying offered")
        element("action-copy").tap()
        XCTAssertEqual(pasted { $0.hasPrefix("mine") }, marked)

        // A picture by itself, and the next one. (By the later of the two: with the keyboard still
        // there after pasting, the first is half under the room's name, where no tap reaches it.)
        let picture = app.descendants(matching: .any).matching(identifier: "media").element(boundBy: 1)
        let whole = element("picture-alone")
        tap(picture, until: whole, "a picture by itself")
        let (previous, next) = (element("media-previous"), element("media-next"))
        XCTAssertTrue(previous.waitForExistence(timeout: 15), "the way to the other picture")
        if previous.isEnabled { previous.tap() }
        try await eventually("the first of the two") { !previous.isEnabled }
        XCTAssertEqual(whole.label, "the top shelf, full size")
        next.tap()
        try await eventually("the second") { !next.isEnabled }
        XCTAssertEqual(whole.label, "Message with a spoiler (colour), full size")
        shot("plain-words-picture")
    }

    /// The words a message is corrected to, where that cannot be done after all (it was deleted
    /// meanwhile, on another device): neither they nor what was being written before are lost.
    func testACorrectionThatCannotBeSentIsThereToSendAgain() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = try await lab.register("cleo\(run)", "cleo-secret-1", signedIn: true)
        let room = "Firing log \(run)"
        let roomId = try await me.createRoom(named: room, invite: [])
        let first = try await me.send("fire at 1180", to: roomId)

        signIn(lab, "cleo\(run)", "cleo-secret-1")
        touch(app.buttons["room \(room)"], until: message("fire at 1180"), "the conversation")
        let composer = element("composer")
        composer.tap()
        composer.typeText("half written")
        press(message("fire at 1180"), until: element("action-edit"), "correcting offered")
        element("action-edit").tap()
        composerHolds("fire at 1180", "what is corrected")
        composer.typeText(" degrees")
        composerHolds("fire at 1180 degrees", "the new words")
        try await me.delete(first, in: roomId)
        try await eventually("deleted here too") { !message("fire at 1180").exists }
        app.buttons["send"].tap()
        // The message is corrected again, with the new words.
        composerHolds("fire at 1180 degrees", "the new words, back")
        XCTAssertTrue(element("drafting").waitForExistence(timeout: 15), "corrected again")
        XCTAssertEqual(element("drafting").label, "Editing your message")
        shot("correction-back")
        // Given up, what was written before is back.
        element("draft-cancel").tap()
        composerHolds("half written", "what was being written")
        XCTAssertFalse(element("drafting").exists, "nothing corrected any more")
    }

    /// What a corrected message said before; a link to a message, copied; and a message
    /// reported to those who run the server.
    func testEarlierVersionsALinkToAMessageAndReportingIt() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = try await lab.register("cas\(run)", "cas-secret-1", signedIn: true)
        let dee = try await lab.register("dee\(run)", "dee-secret-1", signedIn: true)
        let room = "Firing \(run)"
        let roomId = try await dee.createRoom(named: room, invite: [me.userId])
        try await me.join(roomId)
        let kiln = try await dee.send("the kiln is at 800 degrees", to: roomId)
        try await dee.correct(kiln, to: "the kiln is at 780 degrees", in: roomId)
        try await dee.correct(kiln, to: "the kiln is at 760 degrees", in: roomId)
        let lid = try await dee.send("and the lid is shut", to: roomId)

        signIn(lab, "cas\(run)", "cas-secret-1")
        touch(app.buttons["room \(room)"], until: message("the kiln is at 760 degrees"), "the conversation, with the latest correction")
        XCTAssertTrue(message("the kiln is at 760 degrees").label.contains("(edited)"), "said to be corrected")

        // As it was sent, then each correction, with when.
        press(message("the kiln is at 760 degrees"), until: element("action-versions"), "its versions offered")
        element("action-versions").tap()
        let versions = app.descendants(matching: .any).matching(identifier: "version")
        try await eventually("its three versions") { versions.count == 3 }
        let read = (0..<3).map { versions.element(boundBy: $0).label }
        XCTAssertTrue(read[0].hasPrefix("Sent ") && read[0].contains("the kiln is at 800 degrees"), "as it was sent: \(read)")
        XCTAssertTrue(read[1].hasPrefix("Corrected ") && read[1].contains("the kiln is at 780 degrees"), "the first correction: \(read)")
        XCTAssertTrue(read[2].hasPrefix("Corrected ") && read[2].contains("the kiln is at 760 degrees"), "the second: \(read)")
        shot("versions")
        element("versions-close").tap()
        XCTAssertTrue(versions.firstMatch.waitForNonExistence(timeout: 15), "the versions gone")

        // A message that was never corrected has none; a link to it is copied, for others.
        press(message("and the lid is shut"), until: element("action-permalink"), "a link to it offered")
        XCTAssertFalse(element("action-versions").exists, "no versions of what was never corrected")
        element("action-permalink").tap()
        XCTAssertTrue(showing("Link copied.").waitForExistence(timeout: 30), "word that the link was copied")
        shot("link-copied")
        let copied = pasted()
        XCTAssertTrue(copied.hasPrefix("https://matrix.to/#/"), "a link for anyone: \(copied)")
        XCTAssertTrue((copied.removingPercentEncoding ?? copied).contains("\(roomId)/\(lid)"), "to that message in that room: \(copied)")

        // Reported, with why: only someone else's message can be.
        press(message("and the lid is shut"), until: element("action-report"), "reporting offered")
        element("action-report").tap()
        XCTAssertTrue(showing("Report this message?").waitForExistence(timeout: 15), "the question")
        XCTAssertTrue(showing("Nobody in the conversation is told.").exists, "what it means")
        XCTAssertEqual(app.switches["report-ignore"].value as? String, "0", "nobody is ignored unasked")
        write("too hot", in: "report-reason")
        element("report-confirm").tap()
        XCTAssertTrue(showing("Reported.").waitForExistence(timeout: 30), "word that it was reported")
        let ignored = try await me.ignored()
        XCTAssertEqual(ignored, [], "reporting alone ignores nobody")
        try await me.send("a word of my own", to: roomId)
        press(message("a word of my own"), until: element("action-permalink"), "what can be done with one's own")
        XCTAssertFalse(element("action-report").exists, "one's own message is not reported")
    }

    /// One refused report, one accepted report whose ignore fails, then both accepted.
    /// The proxy checks ordering and duplicates. The account itself says whom it ignores.
    func testReportingCanAlsoIgnoreOnlyTheMessagesSender() async throws {
        let lab = try Lab()
        let proxy = try XCTUnwrap(labProxy(), "the lab proxy started by scripts/ios.sh test")
        let run = Lab.run
        let login = "uma\(run)"
        let me = try await lab.register(login, "uma-secret-1", signedIn: true)
        let ben = try await lab.register("ben\(run)", "ben-secret-1", signedIn: true)
        let dee = try await lab.register("dee\(run)", "dee-secret-1", signedIn: true)
        let room = "Glazes \(run)"
        let roomId = try await me.createRoom(named: room, invite: [ben.userId, dee.userId])
        try await ben.join(roomId)
        try await dee.join(roomId)
        let first = try await dee.send("the first glaze", to: roomId)
        let second = try await dee.send("the second glaze", to: roomId)
        let third = try await ben.send("the third glaze", to: roomId)

        // Limit the two failures to this test's unique reason and account.
        let reports = #"/rooms/[^/]+/report/[^/?]+"#
        let ignores = "/user/[^/]*\(login)[^/]*/account_data/m\\.ignored_user_list"
        func refuse(_ method: String, _ path: String, body: String) async throws {
            let rule = try await askProxy(proxy, "POST", "/_proxy/rules", [
                "method": method, "path": path, "body": body, "times": 1,
                "action": "answer", "status": 403, "json": ["errcode": "M_FORBIDDEN", "error": "Not allowed"],
            ]) as? [String: Any]
            let id = try XCTUnwrap(rule?["id"] as? Int)
            addTeardownBlock { _ = try? await askProxy(proxy, "DELETE", "/_proxy/rules/\(id)") }
        }
        try await refuse("POST", reports, body: "refuse \(run)")
        try await refuse("PUT", ignores, body: "dee\(run)")

        signIn(Lab(through: proxy), login, "uma-secret-1")
        touch(app.buttons["room \(room)"], until: message("the third glaze"), "the conversation")
        let ignore = app.switches["report-ignore"]
        func prepare(_ words: String, sender: String) {
            press(message(words), until: element("action-report"), "reporting offered")
            tap(element("action-report"), until: ignore, "the report and its sender")
            XCTAssertEqual(ignore.value as? String, "0")
            XCTAssertTrue(ignore.label.contains("Also ignore this person"))
            XCTAssertTrue(ignore.label.contains(sender), ignore.label)
            ignore.tap()
            XCTAssertEqual(ignore.value as? String, "1")
        }

        prepare("the first glaze", sender: dee.userId)
        element("cancel").tap()
        XCTAssertTrue(ignore.waitForNonExistence(timeout: 10))
        tap(element("action-report"), until: ignore, "asking again after cancelling")
        XCTAssertEqual(ignore.value as? String, "0")
        ignore.tap()
        XCTAssertEqual(ignore.value as? String, "1")
        write("refuse \(run)", in: "report-reason")
        element("report-confirm").tap()
        let error = element("toast")
        XCTAssertTrue(error.waitForExistence(timeout: 30))
        XCTAssertFalse(error.label.contains("Reported"))
        let before = try await me.ignored()
        XCTAssertEqual(before, [])

        prepare("the second glaze", sender: dee.userId)
        element("report-confirm").tap()
        let partial = "Reported, but this person could not be ignored."
        XCTAssertTrue(showing(partial).waitForExistence(timeout: 30))
        let after = try await me.ignored()
        XCTAssertEqual(after, [])

        prepare("the third glaze", sender: ben.userId)
        shot("report-and-ignore")
        write(" wrong colour ", in: "report-reason")
        element("report-confirm").tap()
        XCTAssertTrue(showing("Reported.").waitForExistence(timeout: 30))
        try await eventually("only Ben ignored by Uma") { try await me.ignored() == [ben.userId] }
        XCTAssertTrue(message("the third glaze").waitForNonExistence(timeout: 30))
        XCTAssertTrue(message("the second glaze").waitForExistence(timeout: 15))

        // Keep only requests for this room and account. Neither failure repeats the
        // report, and there is no attempt to ignore anyone after the refused report.
        let result = try await askProxy(proxy, "POST", "/_proxy/log", ["path": "\(reports)|\(ignores)", "bodies": true])
        let requests = try XCTUnwrap(result as? [[String: Any]])
        var actions: [String] = []
        for request in requests {
            let path = try XCTUnwrap(request["path"] as? String)
            let decoded = try XCTUnwrap(URLComponents(string: path)?.path)
            if request["method"] as? String == "POST", decoded.contains("/rooms/\(roomId)/report/") {
                let status = try XCTUnwrap(request["status"] as? Int)
                let body = try XCTUnwrap(request["body"] as? String)
                let json = try JSONSerialization.jsonObject(with: Data(body.utf8)) as? [String: Any]
                let event = try XCTUnwrap(decoded.components(separatedBy: "/report/").last)
                let reason = json?["reason"] as? String ?? ""
                actions.append("report \(event) \(status) [\(reason)]")
            } else if request["method"] as? String == "PUT",
                      decoded.hasSuffix("/user/\(me.userId)/account_data/m.ignored_user_list") {
                let status = try XCTUnwrap(request["status"] as? Int)
                actions.append("ignore \(status)")
            }
        }
        XCTAssertEqual(actions, ["report \(first) 403 [refuse \(run)]", "report \(second) 200 []", "ignore 403",
                                 "report \(third) 200 [wrong colour]", "ignore 200"])
    }

    /// An ignore change on another device must reach the open list without a new
    /// message in the room. The room still keeps the pin until someone unpins it.
    func testIgnoringSomeoneHidesTheirOpenPinAndStillAllowsUnpinning() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = try await lab.register("eve\(run)", "eve-secret-1", signedIn: true)
        let fay = try await lab.register("fay\(run)", "fay-secret-1", signedIn: true)
        let name = "Shelf \(run)"
        let roomId = try await me.createRoom(named: name, invite: [fay.userId])
        try await fay.join(roomId)
        let pin = try await fay.send("glaze the blue ones", to: roomId)
        try await fay.correct(pin, to: "glaze the green ones", in: roomId)
        try await me.setState("m.room.pinned_events", ["pinned": [pin]], in: roomId)
        try await me.send("the kiln is cooling", to: roomId)
        signIn(lab, "eve\(run)", "eve-secret-1")
        touch(app.buttons["room \(name)"], until: message("the kiln is cooling"), "the conversation")
        let bar = app.buttons["pinned-open"]
        let listed = app.buttons["pinned-message"]
        func visible() -> Bool {
            guard listed.exists else { return false }
            let label = listed.label
            return label.contains("fay\(run)") && label.contains("glaze the green ones") && label.contains("(edited)")
        }
        func hidden() -> Bool {
            guard listed.exists else { return false }
            let label = listed.label
            return label.contains("A message that cannot be fetched") && !label.contains("fay\(run)") &&
                !label.contains("glaze") && !label.contains("(edited)")
        }
        touch(bar, until: listed, "the list of pinned messages")
        try await eventually("the sender and the edited message") { visible() }
        let ignoring = ["ignored_users": [fay.userId: [String: Any]()]]
        try await me.setAccountData("m.ignored_user_list", ignoring)
        try await eventually("the sender and words gone from the open list") { hidden() }
        try await me.setAccountData("m.ignored_user_list", ["ignored_users": [String: Any]()])
        try await eventually("the preview back when the sender is no longer ignored") { visible() }
        try await me.setAccountData("m.ignored_user_list", ignoring)
        try await eventually("hidden again") { hidden() }
        app.buttons["pinned-close"].tap()
        XCTAssertTrue(listed.waitForNonExistence(timeout: 15))
        // Nothing the bar could show: no bar, and the room's info still leads to the list.
        XCTAssertTrue(bar.waitForNonExistence(timeout: 15), "no bar for what cannot be shown")
        touch(app.buttons["room-title"], until: element("pinned-row"), "the room's info")
        touch(element("pinned-row"), until: listed, "the list again")
        try await eventually("only a placeholder after reopening") { hidden() }
        shot("pinned-ignored")
        app.buttons["pinned-unpin"].tap()
        XCTAssertTrue(showing("Nothing is pinned here any more.").waitForExistence(timeout: 30))
        try await eventually("the room keeps nothing pinned") { try await me.pinnedEvents(in: roomId).isEmpty }
    }

    /// A pinned message that is deleted, with nothing said after it, leaves the count and the open
    /// list at once, and the bar with the last of them.
    func testADeletedPinLeavesTheBarAndTheListAtOnce() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = try await lab.register("eve\(run)", "eve-secret-1", signedIn: true)
        let name = "Shelf \(run)"
        let roomId = try await me.createRoom(named: name, invite: [])
        let old = try await me.send("the old firing schedule", to: roomId)
        let rule = try await me.send("never open it hot", to: roomId)
        try await me.setState("m.room.pinned_events", ["pinned": [old, rule]], in: roomId)
        try await me.send("the kiln is cooling", to: roomId)
        signIn(lab, "eve\(run)", "eve-secret-1")
        touch(app.buttons["room \(name)"], until: message("the kiln is cooling"), "the conversation")
        let bar = app.buttons["pinned-open"]
        try await eventually("two of them") { pinnedBarCounts(2) }
        let listed = app.buttons.matching(identifier: "pinned-message")
        touch(bar, until: listed.firstMatch, "the list of pinned messages")
        try await eventually("both listed") { listed.count == 2 }
        try await me.delete(old, in: roomId)
        try await eventually("only the other listed") { listed.count == 1 && listed.firstMatch.label.contains("never open it hot") }
        app.buttons["pinned-close"].tap()
        XCTAssertTrue(listed.firstMatch.waitForNonExistence(timeout: 15))
        try await eventually("one of them") { pinnedBarCounts(1) }
        try await me.delete(rule, in: roomId)
        XCTAssertTrue(bar.waitForNonExistence(timeout: 20), "the bar gone with the last of them")
        XCTAssertTrue(message("the kiln is cooling").isHittable, "the conversation as it was")
    }

    /// Above what the conversation holds nothing shows that a pinned message changed: the bar
    /// kept counting a deleted one, and the open list its old words, until something was said.
    func testAPinFarBackThatIsCorrectedOrDeletedChangesAtOnce() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = try await lab.register("fay\(run)", "fay-secret-1", signedIn: true)
        let name = "Kiln diary \(run)"
        let roomId = try await me.createRoom(named: name, invite: [])
        let rule = try await me.send("never open it hot", to: roomId)
        let old = try await me.send("the old firing schedule", to: roomId)
        try await me.setState("m.room.pinned_events", ["pinned": [rule, old]], in: roomId)
        for day in 1...60 { try await me.send("day \(day) of the diary", to: roomId) }
        signIn(lab, "fay\(run)", "fay-secret-1")
        touch(app.buttons["room \(name)"], until: message("day 60 of the diary"), "the conversation")
        let bar = app.buttons["pinned-open"]
        try await eventually("two of them") { pinnedBarCounts(2) }
        let listed = app.buttons.matching(identifier: "pinned-message")
        touch(bar, until: listed.firstMatch, "the list of pinned messages")
        try await eventually("both listed") { listed.count == 2 }
        try await me.correct(old, to: "the new firing schedule", in: roomId)
        try await eventually("the corrected words") { listed.firstMatch.label.contains("the new firing schedule") }
        try await me.delete(old, in: roomId)
        try await eventually("only the other listed") { listed.count == 1 && listed.firstMatch.label.contains("never open it hot") }
        app.buttons["pinned-close"].tap()
        XCTAssertTrue(listed.firstMatch.waitForNonExistence(timeout: 15))
        try await eventually("one of them") { pinnedBarCounts(1) }
        try await me.delete(rule, in: roomId)
        XCTAssertTrue(bar.waitForNonExistence(timeout: 20), "the bar gone with the last of them")
    }

    /// The bar shows the pinned messages one at a time, the one pinned last first: a touch goes
    /// to the one it shows, and the one before it is next, also over a part of the room that
    /// was opened at one far back; around again after the oldest. As Android's PinnedBarTest.
    func testTheBarGoesThroughWhatIsPinned() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = try await lab.register("lia\(run)", "lia-secret-1", signedIn: true)
        let name = "Firing \(run)"
        let roomId = try await me.createRoom(named: name, invite: [])
        let rule = try await me.send("never open it hot", to: roomId)
        for day in 1...120 { try await me.send("day \(day) of the diary", to: roomId) }
        let monday = try await me.send("Monday at noon", to: roomId)
        let friday = try await me.send("Friday at six", to: roomId)
        try await me.send("see you on Tuesday", to: roomId)
        try await me.setState("m.room.pinned_events", ["pinned": [rule, monday, friday]], in: roomId)
        signIn(lab, "lia\(run)", "lia-secret-1")
        touch(app.buttons["room \(name)"], until: message("see you on Tuesday"), "the conversation")
        let preview = app.buttons["pinned-preview"]
        func shows(_ number: Int, _ words: String) async throws {
            try await eventually("\(words) in the bar, \(number) of 3") {
                preview.exists && preview.label.hasPrefix("Pinned message \(number) of 3") && preview.label.contains(words)
            }
        }
        func visit(_ words: String) async throws {
            preview.tap()
            try await eventually("\(words) marked in the conversation, alone") {
                let marked = app.descendants(matching: .any)
                    .matching(NSPredicate(format: "identifier == 'message' AND label CONTAINS 'Linked message'"))
                return marked.count == 1 && marked.firstMatch.label.contains(words) && marked.firstMatch.isHittable
            }
        }
        try await shows(1, "Friday at six")
        XCTAssertTrue(preview.label.contains("lia\(run)"), "and whose it is: \(preview.label)")
        shot("pinned-bar-first")
        try await visit("Friday at six")
        try await shows(2, "Monday at noon")
        // What is said in the room does not move it back.
        try await me.send("both noted", to: roomId)
        XCTAssertTrue(message("both noted").waitForExistence(timeout: 30), "the new message")
        try await shows(2, "Monday at noon")
        try await visit("Monday at noon")
        try await shows(3, "never open it hot")
        // Far back: a part of the room opens at it, whose bar goes on with the first again.
        try await visit("never open it hot")
        XCTAssertTrue(app.buttons["to-latest"].waitForExistence(timeout: 30), "an older part of the room")
        try await shows(1, "Friday at six")
        shot("pinned-bar-far-back")
        app.buttons["to-latest"].tap()
        XCTAssertTrue(element("composer").waitForExistence(timeout: 30), "the conversation as it goes on")
        try await shows(1, "Friday at six")

        // All of them, from its end; the first unpinned while the bar stands at another.
        try await visit("Friday at six")
        try await shows(2, "Monday at noon")
        let listed = app.buttons.matching(identifier: "pinned-message")
        touch(app.buttons["pinned-open"], until: listed.firstMatch, "the list of pinned messages")
        try await eventually("all three listed") { listed.count == 3 }
        app.buttons.matching(identifier: "pinned-unpin").firstMatch.tap()
        try await eventually("two left") { listed.count == 2 }
        app.buttons["pinned-close"].tap()
        XCTAssertTrue(listed.firstMatch.waitForNonExistence(timeout: 15))
        try await eventually("from the one pinned last again") {
            preview.exists && preview.label.hasPrefix("Pinned message 1 of 2") && preview.label.contains("Monday at noon")
        }
        try await me.setState("m.room.pinned_events", ["pinned": [String]()], in: roomId)
        XCTAssertTrue(preview.waitForNonExistence(timeout: 30), "the bar gone with the last of them")
    }

    /// What a room keeps pinned is listed for everyone, and gone to from the list, however
    /// far back; who may pins and unpins, from a message and from the list.
    func testPinnedMessagesAreListedGoneToPinnedAndUnpinned() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = try await lab.register("eve\(run)", "eve-secret-1", signedIn: true)
        let fay = try await lab.register("fay\(run)", "fay-secret-1", signedIn: true)
        let (rules, shelf) = ("Kiln rules \(run)", "Shelf \(run)")
        // A room Eve is only in: its rule is pinned, far back.
        let rulesId = try await fay.createRoom(named: rules, invite: [me.userId])
        try await me.join(rulesId)
        let rule = try await fay.send("never open it hot", to: rulesId)
        // (Further back than the conversation looks for it itself, Found.swift: 120 was at the edge.)
        for n in 1...200 { try await fay.send("small talk \(n)", to: rulesId) }
        try await fay.setState("m.room.pinned_events", ["pinned": [rule]], in: rulesId)
        // And one she runs beside Fay: its first message is a little way back.
        let shelfId = try await fay.createRoom(named: shelf, invite: [me.userId])
        try await me.join(shelfId)
        try await fay.promote(me.userId, in: shelfId)
        let blue = try await fay.send("glaze the blue ones first", to: shelfId)
        for n in 1...40 { try await fay.send("pot \(n) is dry", to: shelfId) }
        let green = try await fay.send("then the green", to: shelfId)

        signIn(lab, "eve\(run)", "eve-secret-1")
        touch(app.buttons["room \(rules)"], until: message("small talk 200"), "the conversation")

        // Listed for everyone: a bar over the conversation says how many, a touch lists them.
        let bar = app.buttons["pinned-open"]
        XCTAssertTrue(bar.waitForExistence(timeout: 60), "the bar of what is pinned")
        XCTAssertTrue(pinnedBarCounts(1), "how many")
        shot("pinned-bar")
        bar.tap()
        let listed = app.buttons.matching(identifier: "pinned-message")
        XCTAssertTrue(listed.firstMatch.waitForExistence(timeout: 30), "the pinned message, listed")
        XCTAssertTrue(listed.firstMatch.label.contains("never open it hot"), listed.firstMatch.label)
        XCTAssertTrue(listed.firstMatch.label.contains("fay\(run)"), "with who wrote it: \(listed.firstMatch.label)")
        XCTAssertNotNil(listed.firstMatch.label.range(of: "[0-9]{1,2}:[0-9]{2}", options: .regularExpression), "and when it was sent: \(listed.firstMatch.label)")
        XCTAssertFalse(app.buttons["pinned-unpin"].exists, "not Eve's to unpin here")
        shot("pinned")
        // Gone to: it is not at hand, so a part of the room is opened at it.
        listed.firstMatch.tap()
        let toLatest = app.buttons["to-latest"]
        XCTAssertTrue(toLatest.waitForExistence(timeout: 60), "an older part of the room")
        let found = message("never open it hot")
        XCTAssertTrue(found.waitForExistence(timeout: 30), "the pinned message")
        try await eventually("the pinned message in sight") { found.isHittable }
        XCTAssertFalse(message("small talk 200").exists, "the latest is not there")
        shot("pinned-gone-to")
        // Nor is pinning offered to her here.
        press(found, until: element("action-permalink"), "what can be done with it")
        XCTAssertFalse(element("action-pin").exists, "pinning is not offered to who may not")
        putAway(element("action-permalink"))
        toLatest.tap()
        XCTAssertTrue(element("composer").waitForExistence(timeout: 30), "the conversation as it goes on")
        // Corrected, it is listed as it reads now, marked as corrected as in the conversation.
        try await fay.correct(rule, to: "never open it while hot", in: rulesId)
        try await fay.send("small talk 201", to: rulesId)
        XCTAssertTrue(message("small talk 201").waitForExistence(timeout: 30), "the room as it goes on")
        bar.tap()
        try await eventually("the pinned message as it reads now") {
            listed.firstMatch.exists && listed.firstMatch.label.contains("never open it while hot")
        }
        XCTAssertTrue(listed.firstMatch.label.contains("(edited)"), "marked as corrected: \(listed.firstMatch.label)")
        shot("pinned-edited")
        app.buttons["pinned-close"].tap()
        XCTAssertTrue(listed.firstMatch.waitForNonExistence(timeout: 10), "the list put away")
        let other = app.buttons["room \(shelf)"]
        for _ in 0..<3 where !other.exists {
            back()
            _ = other.waitForExistence(timeout: 5)
        }

        // Where she may: pinned from what can be done with a message.
        touch(other, until: message("then the green"), "the other conversation")
        XCTAssertFalse(bar.exists, "nothing pinned here yet")
        still(message("then the green"))
        let place = message("then the green").frame
        press(message("then the green"), until: element("action-pin"), "pinning offered")
        XCTAssertEqual(element("action-pin").label, "Pin")
        // Over the actions, which message they are for.
        let about = element("actions-about")
        XCTAssertTrue(about.label.contains("fay\(run)") && about.label.contains("then the green"), "which message it is about: \(about.label)")
        element("action-pin").tap()
        XCTAssertTrue(bar.waitForExistence(timeout: 30), "the bar, now that something is pinned")
        try await eventually("its mark on the message") { message("then the green").label.contains("Pinned") }
        // The bar comes over the conversation without moving it.
        try await Task.sleep(for: .milliseconds(600))
        // (As wide as it is with the pin beside its time.)
        let marked = message("then the green").frame
        standsStill(message("then the green"), at: CGRect(origin: place.origin, size: CGSize(width: marked.width, height: place.height)),
                    "the conversation stands still as the bar comes")
        try await eventually("the room keeps it pinned") { try await fay.pinnedEvents(in: shelfId) == [green] }
        // Fay pins another: the bar counts both, and the list has the one pinned last first.
        try await fay.setState("m.room.pinned_events", ["pinned": [green, blue]], in: shelfId)
        try await fay.send("two are pinned now", to: shelfId)
        try await eventually("both counted") { pinnedBarCounts(2) }
        XCTAssertFalse(message("glaze the blue ones first").isHittable, "the first message is out of sight")
        bar.tap()
        try await eventually("both listed") { listed.count == 2 }
        XCTAssertTrue(listed.element(boundBy: 0).label.contains("glaze the blue ones first"), "the one pinned last comes first")
        XCTAssertTrue(listed.element(boundBy: 1).label.contains("then the green"))
        XCTAssertEqual(app.buttons.matching(identifier: "pinned-unpin").count, 2, "each can be unpinned by who may")
        shot("pinned-two")
        // Gone to where it is at hand: brought into view in the conversation itself.
        listed.element(boundBy: 0).tap()
        try await eventually("the pinned message in sight, in the conversation as it goes on") {
            message("glaze the blue ones first").isHittable
        }
        XCTAssertTrue(element("looking").waitForNonExistence(timeout: 30), "no longer looked for")
        XCTAssertFalse(toLatest.exists, "not an older part of the room")
        XCTAssertTrue(element("composer").exists, "the box is still there")
        // What is pinned says so in what can be done with it, and is unpinned there.
        press(message("glaze the blue ones first"), until: element("action-pin"), "unpinning offered")
        XCTAssertEqual(element("action-pin").label, "Unpin")
        element("action-pin").tap()
        try await eventually("one left") { pinnedBarCounts(1) }
        try await eventually("the room keeps one pinned") { try await fay.pinnedEvents(in: shelfId) == [green] }
        // And the last one from the list: then nothing is, and the bar goes.
        bar.tap()
        XCTAssertTrue(app.buttons["pinned-unpin"].waitForExistence(timeout: 30), "the way to unpin, in the list")
        app.buttons["pinned-unpin"].tap()
        XCTAssertTrue(showing("Nothing is pinned here any more.").waitForExistence(timeout: 30), "nothing pinned any more")
        try await eventually("the room keeps nothing pinned") { try await fay.pinnedEvents(in: shelfId).isEmpty }
        shot("pinned-none")
        app.buttons["pinned-close"].tap()
        XCTAssertTrue(bar.waitForNonExistence(timeout: 30), "the bar gone with the last one")
    }

    /// A refusal leaves the same pin in the sheet, ready to try again.
    func testUnpinFromTheListCanBeTriedAgainAfterARefusal() async throws {
        let lab = try Lab()
        let proxy = try XCTUnwrap(labProxy(), "the lab proxy for the refusal")
        let me = "eve\(Lab.run)"
        try await lab.register(me, "eve-secret-1")
        let fay = try await lab.register("fay\(Lab.run)", "fay-secret-1", signedIn: true)
        let shelf = "Shelf \(Lab.run)"
        let user = "@\(me):\(fay.server)"
        let room = try await fay.createRoom(named: shelf, invite: [user])
        try await fay.promote(user, in: room)
        let words = "keep the green pots here"
        let pin = try await fay.send(words, to: room)
        try await fay.setState("m.room.pinned_events", ["pinned": [pin]], in: room)
        signIn(Lab(through: proxy), me, "eve-secret-1")
        accept(shelf, saying: words)

        let bar = app.buttons["pinned-open"]
        let rows = app.buttons.matching(identifier: "pinned-message")
        let buttons = app.buttons.matching(identifier: "pinned-unpin")
        let unpin = buttons.firstMatch
        func checkRow() {
            XCTAssertEqual(rows.count, 1)
            XCTAssertTrue(rows.firstMatch.label.contains(words))
            XCTAssertEqual(buttons.count, 1)
            XCTAssertEqual(unpin.label, "Unpin")
            XCTAssertTrue(unpin.value == nil || unpin.value as? String == "")
            XCTAssertTrue(unpin.isEnabled && unpin.isHittable)
        }
        touch(bar, until: unpin, "the only pin in the sheet")
        checkRow()

        // The server's own words stay out of the app (MessageWork.pinFailure): it says why in its own.
        let reason = "This message must stay pinned."
        let said = "You do not have permission to unpin messages here."
        // Match this fresh room only. Ruma leaves the ! and : in a room ID in the path.
        let allowed = CharacterSet.alphanumerics.union(CharacterSet(charactersIn: "-._~!:+"))
        let encoded = try XCTUnwrap(room.addingPercentEncoding(withAllowedCharacters: allowed))
        let path = "/rooms/" + NSRegularExpression.escapedPattern(for: encoded) + #"/state/m\.room\.pinned_events/?(?:\?.*)?$"#
        let rule = try await askProxy(proxy, "POST", "/_proxy/rules", [
            "action": "answer", "method": "PUT", "path": path, "body": #""pinned"\s*:\s*\[\s*\]"#,
            "times": 1, "status": 403, "json": ["errcode": "M_FORBIDDEN", "error": reason],
        ]) as? [String: Any]
        let id = try XCTUnwrap(rule?["id"] as? Int)
        let rulePath = "/_proxy/rules/\(id)"
        addTeardownBlock { _ = try await askProxy(proxy, "DELETE", rulePath) }

        unpin.tap()
        try await eventually("the refusal rule matched the attempt to remove this room's last pin") {
            let rules = try await askProxy(proxy, "GET", "/_proxy/rules") as? [[String: Any]]
            return rules?.contains {
                $0["id"] as? Int == id && $0["action"] as? String == "answer" && $0["hits"] as? Int == 1
            } == true
        }
        let refused = Date()
        let toast = element("pinned-refusal")
        let present = toast.waitForExistence(timeout: 1.5)
        let explained = present && toast.label == said && !toast.label.contains(reason)
        let hittable = present && toast.isHittable
        let frame = present ? toast.frame : .zero
        let elapsed = Date().timeIntervalSince(refused)
        shot("pinned-unpin-refused")
        note("pinned-unpin-refused after 403 rule hit +\(elapsed)s, toast AX \(present), reason \(explained), "
             + "hittable \(hittable), frame \(frame). Review the picture for visibility over the open sheet.")
        checkRow()
        let kept = try await fay.state("m.room.pinned_events", in: room)
        XCTAssertEqual(kept?["pinned"] as? [String], [pin])
        XCTAssertTrue(toast.waitForNonExistence(timeout: 15))
        checkRow()

        unpin.tap()
        XCTAssertTrue(showing("Nothing is pinned here any more.").waitForExistence(timeout: 30))
        XCTAssertEqual(rows.count, 0)
        XCTAssertEqual(buttons.count, 0)
        try await eventually("the server returned an empty list of pins") {
            let now = try await fay.state("m.room.pinned_events", in: room)
            return now?["pinned"] as? [String] == []
        }
        app.buttons["pinned-close"].tap()
        XCTAssertTrue(bar.waitForNonExistence(timeout: 30))
        // Check the earlier observation last so that a hidden toast cannot mask the retry.
        XCTAssertTrue(explained, "expected the refusal in the app's words over the open list, not the server's")
        // A toast behind the sheet can still expose its accessibility label.
        XCTAssertTrue(hittable, "the refusal toast must be in front of the pinned list")
    }

    /// One change at a time for the whole list. Close still works, and a late
    /// refusal belongs in the conversation once the list has gone.
    func testClosingTheListWhileAnUnpinIsPendingShowsTheRefusalInTheConversation() async throws {
        try await delayedUnpin(reopen: false)
    }

    func testReopeningTheListWhileAnUnpinIsPendingShowsTheRefusalThere() async throws {
        try await delayedUnpin(reopen: true)
    }

    private func twoPins(in lab: Lab, through proxy: String) async throws -> (Someone, String, String, String) {
        let me = "eve\(Lab.run)"
        try await lab.register(me, "eve-secret-1")
        let fay = try await lab.register("fay\(Lab.run)", "fay-secret-1", signedIn: true)
        let shelf = "Shelf \(Lab.run)"
        let user = "@\(me):\(fay.server)"
        let room = try await fay.createRoom(named: shelf, invite: [user])
        try await fay.promote(user, in: room)
        let older = try await fay.send("the blue pots", to: room)
        let newer = try await fay.send("the green pots", to: room)
        try await fay.setState("m.room.pinned_events", ["pinned": [older, newer]], in: room)
        signIn(Lab(through: proxy), me, "eve-secret-1")
        accept(shelf, saying: "the green pots")
        return (fay, room, older, newer)
    }

    /// The refusal to unpin runs to several lines on the sheet at AX2. A long reason from the
    /// server stays out of it: the app says why in its own words (MessageWork.pinFailure).
    func testAtAX2TheListHasRoomForALongUnpinRefusal() async throws {
        let lab = try Lab()
        let proxy = try XCTUnwrap(labProxy(), "the lab proxy for the long refusal")
        app.launchArguments += ["-UIPreferredContentSizeCategoryName", "UICTContentSizeCategoryAccessibilityL"]
        let (fay, room, older, newer) = try await twoPins(in: lab, through: proxy)
        let close = app.buttons["pinned-close"]
        let rows = app.buttons.matching(identifier: "pinned-message")
        let buttons = app.buttons.matching(identifier: "pinned-unpin")
        touch(app.buttons["pinned-open"], until: buttons.firstMatch, "the pins")
        func ready() async throws {
            try await eventually("the green pots first, ready to unpin") {
                rows.count == 2 && rows.firstMatch.label.contains("the green pots")
                    && rows.element(boundBy: 1).label.contains("the blue pots")
                    && buttons.count == 2 && buttons.firstMatch.label == "Unpin"
                    && buttons.firstMatch.isEnabled && buttons.firstMatch.isHittable
            }
        }
        try await ready()

        let reason = "The green pots must stay pinned while the kiln is hot. "
            + "Ask the workshop leader to check the firing schedule before Friday."
        let said = "You do not have permission to unpin messages here."
        let allowed = CharacterSet.alphanumerics.union(CharacterSet(charactersIn: "-._~!:+"))
        let encoded = try XCTUnwrap(room.addingPercentEncoding(withAllowedCharacters: allowed))
        let path = "/rooms/" + NSRegularExpression.escapedPattern(for: encoded) + #"/state/m\.room\.pinned_events/?(?:\?.*)?$"#
        let blue = #""pinned"\s*:\s*\[\s*"# + NSRegularExpression.escapedPattern(for: "\"\(older)\"") + #"\s*\]"#
        let rule = try await askProxy(proxy, "POST", "/_proxy/rules", [
            "action": "answer", "method": "PUT", "path": path, "body": blue, "times": 1,
            "status": 403, "json": ["errcode": "M_FORBIDDEN", "error": reason],
        ]) as? [String: Any]
        let id = try XCTUnwrap(rule?["id"] as? Int)
        let rulePath = "/_proxy/rules/\(id)"
        addTeardownBlock { _ = try await askProxy(proxy, "DELETE", rulePath) }

        // Keep the picture and the accessibility frame within the four seconds the toast lasts.
        let screen = app.windows.firstMatch.frame
        let toast = element("pinned-refusal")
        XCTAssertFalse(toast.exists)
        buttons.firstMatch.tap()
        let present = toast.waitForExistence(timeout: 2)
        let captured = shot("pinned-unpin-long-ax2")
        let item = present ? (try? toast.snapshot()) : nil
        let hittable = present && toast.isHittable
        let frame = item?.frame ?? .zero
        let onSheet = close.exists && close.isHittable && frame.minY >= close.frame.maxY
        let label = item?.label ?? ""
        // Even with no spaces or margins these words need this many lines at AX2.
        // This only catches too little space. Check the picture as far as the last word.
        let font = UIFont.preferredFont(forTextStyle: .subheadline, compatibleWith: UITraitCollection(
            preferredContentSizeCategory: .accessibilityLarge))
        let width = label.split(separator: " ").reduce(CGFloat.zero) { total, word in
            total + (String(word) as NSString).size(withAttributes: [.font: font]).width
        }
        let lines = (width / max(1, frame.width)).rounded(.up)
        note("pinned-unpin-long-ax2 screen \(screen), toast \(frame), line \(font.lineHeight), "
             + "need at least \(lines) lines, label \(label), hittable \(hittable)")

        // (Read once the proxy has noted each answer: the app can show the refusal, and have
        // the retry's answer, before the proxy has noted what it sent.)
        func changes() async throws -> [[String: Any]] {
            try await proxyLogSettled(proxy, ["method": "PUT", "path": path])
        }
        let puts = try await changes()
        XCTAssertEqual(puts.count, 1)
        let refused = try XCTUnwrap(puts.first)
        XCTAssertEqual(refused["rule"] as? Int, id)
        XCTAssertEqual(refused["status"] as? Int, 403)
        XCTAssertTrue(refused["upstream"] is NSNull)
        let kept = try await fay.state("m.room.pinned_events", in: room)
        XCTAssertTrue(kept?["pinned"] as? [String] == [older, newer])
        XCTAssertTrue(toast.waitForNonExistence(timeout: 15))
        try await ready()
        buttons.firstMatch.tap()
        try await eventually("only the blue pots left in the list and on the server") {
            let now = try await fay.state("m.room.pinned_events", in: room)
            return now?["pinned"] as? [String] == [older] && rows.count == 1
                && rows.firstMatch.label.contains("the blue pots") && buttons.count == 1 && buttons.firstMatch.isEnabled
        }
        close.tap()
        XCTAssertTrue(close.waitForNonExistence(timeout: 5))
        let retried = try await changes()
        XCTAssertEqual(retried.count, 2)
        XCTAssertEqual(retried.last?["upstream"] as? Int, 200)
        XCTAssertEqual(retried.last?["status"] as? Int, 200)
        XCTAssertTrue(captured && onSheet && hittable, "the reason over the open list")
        XCTAssertEqual(label, said, "the whole refusal, in the app's words, in the accessibility label")
        XCTAssertFalse(label.contains("kiln"), "none of the server's words")
        XCTAssertTrue(!frame.isEmpty && screen.contains(frame), "the whole toast on screen")
        XCTAssertGreaterThanOrEqual((frame.height / font.lineHeight).rounded(), lines, "room for the refusal at AX2")
    }

    private func delayedUnpin(reopen: Bool) async throws {
        let lab = try Lab()
        let proxy = try XCTUnwrap(labProxy(), "the lab proxy for the delayed refusal")
        let (fay, room, older, newer) = try await twoPins(in: lab, through: proxy)

        let bar = app.buttons["pinned-open"]
        let close = app.buttons["pinned-close"]
        let rows = app.buttons.matching(identifier: "pinned-message")
        let buttons = app.buttons.matching(identifier: "pinned-unpin")
        func checkList() async throws {
            try await eventually("both pins can be removed, newest first") {
                rows.count == 2 && rows.element(boundBy: 0).label.contains("the green pots")
                    && rows.element(boundBy: 1).label.contains("the blue pots") && buttons.count == 2
                    && buttons.element(boundBy: 0).isEnabled && buttons.element(boundBy: 1).isEnabled
                    && buttons.firstMatch.isHittable
            }
        }
        touch(bar, until: buttons.firstMatch, "the pins")
        try await checkList()

        // Count even a second PUT, to either row, until this room's rule is removed.
        // Said in the app's words, over the list when it is open again, else over the conversation.
        let reason = "The green pots must stay pinned."
        let said = "You do not have permission to unpin messages here."
        let allowed = CharacterSet.alphanumerics.union(CharacterSet(charactersIn: "-._~!:+"))
        let encoded = try XCTUnwrap(room.addingPercentEncoding(withAllowedCharacters: allowed))
        let path = "/rooms/" + NSRegularExpression.escapedPattern(for: encoded) + #"/state/m\.room\.pinned_events/?(?:\?.*)?$"#
        let rule = try await askProxy(proxy, "POST", "/_proxy/rules", [
            "action": "answer", "method": "PUT", "path": path, "wait": true, "seconds": 30, "times": 2,
            "status": 403, "json": ["errcode": "M_FORBIDDEN", "error": reason],
        ]) as? [String: Any]
        let id = try XCTUnwrap(rule?["id"] as? Int)
        let rulePath = "/_proxy/rules/\(id)"
        addTeardownBlock { _ = try await askProxy(proxy, "DELETE", rulePath) }
        func held() async throws -> Bool {
            let rules = try await askProxy(proxy, "GET", "/_proxy/rules") as? [[String: Any]]
            return rules?.contains {
                $0["id"] as? Int == id && $0["action"] as? String == "answer"
                    && $0["hits"] as? Int == 1 && $0["holding"] as? Int == 1
            } == true
        }

        // Observe first, assert after releasing the request, even on a broken build.
        func observe(_ seconds: Double, _ check: () async throws -> Bool) async throws -> Bool {
            let until = Date().addingTimeInterval(seconds)
            repeat {
                if try await check() { return true }
                try await Task.sleep(for: .milliseconds(100))
            } while Date() < until
            return false
        }
        buttons.firstMatch.tap()
        let pending = try await observe(10) { try await held() }
        func locked() -> Bool {
            buttons.count == 2 && !buttons.element(boundBy: 0).isEnabled && !buttons.element(boundBy: 1).isEnabled
        }
        let disabled = try await observe(2) { locked() }
        shot(reopen ? "pinned-unpin-before-reopen" : "pinned-unpin-pending")
        let canClose = close.exists && close.isEnabled && close.isHittable
        if canClose { close.tap() }
        let closed = try await observe(5) { !close.exists && bar.exists && bar.isHittable }
        var reopened = false
        if reopen && closed {
            bar.tap()
            reopened = try await observe(5) { close.exists && close.isHittable && locked() }
        }
        let stillHeld = try await held()
        // Deleting just this rule releases its answer and leaves the retry untouched.
        _ = try await askProxy(proxy, "DELETE", rulePath)
        let toast = element(reopen ? "pinned-refusal" : "toast")
        let explained = try await observe(5) {
            toast.exists && toast.label == said && !toast.label.contains(reason) && toast.isHittable
        }
        shot(reopen ? "pinned-unpin-after-reopen" : "pinned-unpin-after-close")
        let kept = try await fay.state("m.room.pinned_events", in: room)
        XCTAssertTrue(canClose && closed, "Close must return to the conversation while the change is pending")
        if reopen { XCTAssertTrue(reopened, "the change must still be pending in the reopened list") }
        XCTAssertTrue(pending && stillHeld, "exactly one PUT held before and after Close")
        XCTAssertEqual(kept?["pinned"] as? [String], [older, newer])
        var settled = false
        var remaining: TimeInterval = 15
        if !reopen {
            // The first picture can catch the toast fading in. Keep a second one past
            // Motion.enter's 300 ms, within the same wait for the toast to disappear.
            let deadline = Date().addingTimeInterval(remaining)
            try await Task.sleep(for: .milliseconds(500))
            let inConversation = !close.exists && bar.exists && bar.isHittable
            let stillExplained = toast.exists && toast.label == said && toast.isHittable
            let captured = shot("pinned-unpin-after-close-settled")
            settled = inConversation && stillExplained && captured
            remaining = min(remaining, deadline.timeIntervalSinceNow)
        }
        XCTAssertTrue(remaining > 0 && toast.waitForNonExistence(timeout: remaining))

        if !reopen { touch(bar, until: buttons.firstMatch, "the pins after closing") }
        try await checkList()
        buttons.firstMatch.tap()
        try await eventually("only the older pin left on the server") {
            let now = try await fay.state("m.room.pinned_events", in: room)
            return now?["pinned"] as? [String] == [older]
        }
        try await eventually("the remaining pin ready to change") {
            rows.count == 1 && rows.firstMatch.label.contains("the blue pots")
                && buttons.count == 1 && buttons.firstMatch.isEnabled
        }
        close.tap()
        XCTAssertTrue(close.waitForNonExistence(timeout: 5))
        XCTAssertTrue(explained, reopen ? "show the reason on the reopened list" : "show the reason over the conversation")
        XCTAssertTrue(disabled, "both Unpin buttons must be disabled until the change finishes")
        if !reopen { XCTAssertTrue(settled, "keep the reason visible over the conversation after the fade-in") }
    }

    /// The change has reached the room, but the app is still asking what remains pinned.
    func testUnpinStaysDisabledUntilTheListHasRefreshedAfterTheWrite() async throws {
        let lab = try Lab()
        let proxy = try XCTUnwrap(labProxy(), "the lab proxy for the pin refresh")
        let (fay, room, older, newer) = try await twoPins(in: lab, through: proxy)
        let bar = app.buttons["pinned-open"]
        let close = app.buttons["pinned-close"]
        let rows = app.buttons.matching(identifier: "pinned-message")
        let buttons = app.buttons.matching(identifier: "pinned-unpin")
        touch(bar, until: buttons.firstMatch, "both pins")
        try await eventually("green before blue and both ready") {
            rows.count == 2 && rows.element(boundBy: 0).label.contains("the green pots")
                && rows.element(boundBy: 1).label.contains("the blue pots") && buttons.count == 2
                && buttons.firstMatch.isHittable && buttons.firstMatch.isEnabled && buttons.element(boundBy: 1).isEnabled
        }
        let before = try await fay.state("m.room.pinned_events", in: room)
        XCTAssertTrue(before?["pinned"] as? [String] == [older, newer])

        // Pass the initial GET and the PUT. Hold only replies with blue alone, including
        // any other reads from this room while the new state comes back with sync.
        let allowed = CharacterSet.alphanumerics.union(CharacterSet(charactersIn: "-._~!:+"))
        let encoded = try XCTUnwrap(room.addingPercentEncoding(withAllowedCharacters: allowed))
        let path = "/rooms/" + NSRegularExpression.escapedPattern(for: encoded) + #"/state/m\.room\.pinned_events/?(?:\?.*)?$"#
        let blue = #""pinned"\s*:\s*\[\s*"# + NSRegularExpression.escapedPattern(for: "\"\(older)\"") + #"\s*\]"#
        let rule = try await askProxy(proxy, "POST", "/_proxy/rules", [
            "action": "hold", "method": "GET", "path": path, "response": blue, "seconds": 30,
        ]) as? [String: Any]
        let id = try XCTUnwrap(rule?["id"] as? Int)
        let rulePath = "/_proxy/rules/\(id)"
        addTeardownBlock { _ = try await askProxy(proxy, "DELETE", rulePath) }

        func write() async throws -> Int? {
            let log = try await askProxy(proxy, "POST", "/_proxy/log", [
                "method": "PUT", "path": path, "bodies": true,
            ]) as? [[String: Any]]
            guard let log, log.count == 1, let put = log.first, put["state"] as? String == "done",
                  put["upstream"] as? Int == 200, put["status"] as? Int == 200,
                  let body = put["body"] as? String,
                  let json = try JSONSerialization.jsonObject(with: Data(body.utf8)) as? [String: Any],
                  json["pinned"] as? [String] == [older] else { return nil }
            return put["id"] as? Int
        }
        func refresh(after change: Int, held: Bool) async throws -> Int? {
            let log = try await askProxy(proxy, "POST", "/_proxy/log", [
                "method": "GET", "path": path, "since": change, "response": blue,
            ]) as? [[String: Any]]
            guard let read = log?.first, read["rule"] as? Int == id, read["fault"] as? String == "hold",
                  read["upstream"] as? Int == 200, read["state"] as? String == (held ? "held" : "done"),
                  (held ? read["status"] is NSNull : read["status"] as? Int == 200) else { return nil }
            return read["id"] as? Int
        }
        buttons.firstMatch.tap()
        try await eventually("one successful PUT followed by a held refresh", seconds: 10) {
            guard let change = try await write() else { return false }
            return try await refresh(after: change, held: true) != nil
        }
        let written = try await write()
        let change = try XCTUnwrap(written)
        let pending = try await refresh(after: change, held: true)
        let request = try XCTUnwrap(pending)
        let after = try await fay.state("m.room.pinned_events", in: room)
        func waitingForPins() -> Bool {
            let visible = buttons.allElementsBoundByIndex
            return close.exists && close.isEnabled && close.isHittable && !visible.isEmpty
                && visible.count == rows.count && visible.allSatisfy { $0.exists && !$0.isEnabled }
        }
        let disabled = waitingForPins()
        let captured = shot("pin-refresh-pending")
        let stillDisabled = waitingForPins()
        let waiting = try await refresh(after: change, held: true)
        _ = try await askProxy(proxy, "DELETE", rulePath)
        XCTAssertTrue(after?["pinned"] as? [String] == [older])
        XCTAssertTrue(disabled && stillDisabled && captured, "Close remains available but Unpin must wait for the refresh")
        XCTAssertEqual(waiting, request, "the same GET was held throughout the observation")
        try await eventually("the held answer delivered and only blue left, ready to change") {
            guard try await refresh(after: change, held: false) == request else { return false }
            return rows.count == 1 && rows.firstMatch.label.contains("the blue pots") && buttons.count == 1
                && buttons.firstMatch.isEnabled && buttons.firstMatch.isHittable
        }
        XCTAssertTrue(shot("pin-refresh-ready"))
        close.tap()
        try await eventually("one pin in the conversation") { pinnedBarCounts(1) }
        let done = try await write()
        XCTAssertEqual(done, change, "no other pin change")
    }

    /// A fast second touch on Unpin, another row and Pin on a different message
    /// must leave only the first change in flight.
    func testRapidUnpinTapsAndTheMessageMenuSendOnlyOneChange() async throws {
        let lab = try Lab()
        let proxy = try XCTUnwrap(labProxy(), "the lab proxy for the pending change")
        let me = "eve\(Lab.run)"
        try await lab.register(me, "eve-secret-1")
        let fay = try await lab.register("fay\(Lab.run)", "fay-secret-1", signedIn: true)
        let shelf = "Shelf \(Lab.run)"
        let user = "@\(me):\(fay.server)"
        let room = try await fay.createRoom(named: shelf, invite: [user])
        try await fay.promote(user, in: room)
        let older = try await fay.send("the blue pots", to: room)
        let newer = try await fay.send("the green pots", to: room)
        try await fay.setState("m.room.pinned_events", ["pinned": [older, newer]], in: room)
        try await fay.send("the red pots", to: room)
        signIn(Lab(through: proxy), me, "eve-secret-1")
        accept(shelf, saying: "the red pots")

        let bar = app.buttons["pinned-open"]
        let rows = app.buttons.matching(identifier: "pinned-message")
        let buttons = app.buttons.matching(identifier: "pinned-unpin")
        let green = buttons.element(boundBy: 0)
        let blue = buttons.element(boundBy: 1)
        touch(bar, until: buttons.firstMatch, "the pins")
        try await eventually("both ways to unpin, newest first") {
            rows.count == 2 && rows.element(boundBy: 0).label.contains("the green pots")
                && rows.element(boundBy: 1).label.contains("the blue pots") && buttons.count == 2
                && green.isEnabled && blue.isEnabled && green.isHittable && blue.isHittable
        }

        // Stall before forwarding, so sync cannot give away the answer during these taps.
        // Match every pin PUT for this room, including a duplicate with a different body.
        let allowed = CharacterSet.alphanumerics.union(CharacterSet(charactersIn: "-._~!:+"))
        let encoded = try XCTUnwrap(room.addingPercentEncoding(withAllowedCharacters: allowed))
        let path = "/rooms/" + NSRegularExpression.escapedPattern(for: encoded) + #"/state/m\.room\.pinned_events/?(?:\?.*)?$"#
        let rule = try await askProxy(proxy, "POST", "/_proxy/rules", [
            "action": "stall", "method": "PUT", "path": path, "seconds": 30,
        ]) as? [String: Any]
        let id = try XCTUnwrap(rule?["id"] as? Int)
        let rulePath = "/_proxy/rules/\(id)"
        addTeardownBlock { _ = try await askProxy(proxy, "DELETE", rulePath) }
        func onlyPut(_ state: String) async throws -> Int? {
            let query: [String: Any] = ["method": "PUT", "path": path, "bodies": true]
            // (Done: read once the proxy has noted the answer, which it does only after the
            // app has it. Held: as it is now.)
            let log: [[String: Any]]?
            if state == "done" {
                log = try await proxyLogSettled(proxy, query)
            } else {
                log = try await askProxy(proxy, "POST", "/_proxy/log", query) as? [[String: Any]]
            }
            guard let log, log.count == 1, let put = log.first, put["rule"] as? Int == id,
                  put["fault"] as? String == "stall", put["state"] as? String == state,
                  let body = put["body"] as? String,
                  let json = try JSONSerialization.jsonObject(with: Data(body.utf8)) as? [String: Any],
                  json["pinned"] as? [String] == [older] else { return nil }
            if state == "done" {
                guard put["upstream"] as? Int == 200, put["status"] as? Int == 200 else { return nil }
            }
            return put["id"] as? Int
        }

        // Touch the screen even when XCTest would decline to tap a disabled button.
        func twice(_ target: XCUIElement) {
            still(target)
            let frame = target.frame
            let screen = app.frame
            XCTAssertTrue(!frame.isEmpty && screen.contains(frame))
            note("pin-taps double touch at centre of \(frame), enabled \(target.isEnabled)")
            app.coordinate(withNormalizedOffset: .zero)
                .withOffset(CGVector(dx: frame.midX - screen.minX, dy: frame.midY - screen.minY)).doubleTap()
        }
        twice(green)
        try await eventually("only the unpin of green held", seconds: 5) { try await onlyPut("held") != nil }
        let pending = try await onlyPut("held")
        let request = try XCTUnwrap(pending)
        XCTAssertFalse(green.isEnabled || blue.isEnabled)
        twice(blue)
        XCTAssertEqual(buttons.count, 2)
        XCTAssertFalse(green.isEnabled || blue.isEnabled)
        shot("pin-taps-list")
        let close = app.buttons["pinned-close"]
        close.tap()
        XCTAssertTrue(close.waitForNonExistence(timeout: 5))
        let menu = element("action-pin")
        let red = message("the red pots")
        try await eventually("back at the unpinned message", seconds: 3) { red.exists && red.isHittable }
        red.press(forDuration: 1)
        XCTAssertTrue(menu.waitForExistence(timeout: 5))
        XCTAssertEqual(menu.label, "Pin")
        XCTAssertFalse(menu.isEnabled)
        twice(menu)
        XCTAssertTrue(menu.exists && !menu.isEnabled, "the disabled action leaves the menu open")
        shot("pin-taps-menu")
        let before = try await fay.state("m.room.pinned_events", in: room)
        XCTAssertTrue(before?["pinned"] as? [String] == [older, newer])
        let waiting = try await onlyPut("held")
        XCTAssertEqual(waiting, request, "the same single PUT after all three double taps")
        note("pin-taps one PUT held, both rows disabled, menu Pin disabled, two pins still on the server")

        _ = try await askProxy(proxy, "DELETE", rulePath)
        try await eventually("Pin available in the same menu") { menu.exists && menu.isEnabled && menu.isHittable }
        XCTAssertEqual(menu.label, "Pin")
        putAway(menu)
        try await eventually("one pin in the conversation") { pinnedBarCounts(1) }
        touch(bar, until: buttons.firstMatch, "the remaining pin")
        try await eventually("only blue left, ready to change") {
            rows.count == 1 && rows.firstMatch.label.contains("the blue pots")
                && buttons.count == 1 && buttons.firstMatch.isEnabled && buttons.firstMatch.isHittable
        }
        shot("pin-taps-remaining")
        let after = try await fay.state("m.room.pinned_events", in: room)
        XCTAssertTrue(after?["pinned"] as? [String] == [older])
        let done = try await onlyPut("done")
        XCTAssertEqual(done, request, "the same single PUT completed with HTTP 200")
        note("pin-taps one PUT completed, menu restored, only blue pinned in the list and on the server")
    }

    /// Who has read up to where: under the last message each has read; a touch lists them,
    /// and each of them leads to who it is.
    func testWhoHasReadUpToWhereAndWhoTheyAre() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = try await lab.register("gus\(run)", "gus-secret-1", signedIn: true)
        let hal = try await lab.register("hal\(run)", "hal-secret-1", signedIn: true)
        let ida = try await lab.register("ida\(run)", "ida-secret-1", signedIn: true)
        let room = "Lunch \(run)"
        let roomId = try await hal.createRoom(named: room, invite: [me.userId, ida.userId])
        try await me.join(roomId)
        try await ida.join(roomId)
        try await hal.send("lunch at one?", to: roomId)

        signIn(lab, "gus\(run)", "gus-secret-1")
        touch(app.buttons["room \(room)"], until: message("lunch at one?"), "the conversation")
        let composer = element("composer")
        composer.tap()
        composer.typeText("yes, at the usual place")
        app.buttons["send"].tap()
        let first = try await sent("yes, at the usual place", in: roomId, seenBy: hal)
        // Nobody has read it yet: Hal has come as far as his own message (as in Element,
        // who wrote something is among those who have read up to it).
        let readers = app.buttons.matching(identifier: "readers")
        try await eventually("Hal under his own message, and nobody under the answer") {
            readers.count == 1 && readers.firstMatch.label == "Read by hal\(run)"
                && readers.firstMatch.frame.midY < message("yes, at the usual place").frame.midY
        }

        // Both read it: their pictures under it, read out by name.
        try await hal.hasRead(upTo: first, in: roomId)
        try await ida.hasRead(upTo: first, in: roomId)
        try await eventually("both have read it") {
            readers.count == 1 && readers.firstMatch.label.contains("hal\(run)") && readers.firstMatch.label.contains("ida\(run)")
        }
        XCTAssertTrue(readers.firstMatch.label.hasPrefix("Read by "), readers.firstMatch.label)
        shot("read-by")

        // Hal reads on: he is under the next message now, Ida still under the first.
        composer.tap()
        composer.typeText("and bring the glaze list")
        app.buttons["send"].tap()
        let second = try await sent("and bring the glaze list", in: roomId, seenBy: hal)
        try await hal.hasRead(upTo: second, in: roomId)
        let byIda = app.buttons.matching(NSPredicate(format: "identifier == 'readers' AND label == %@", "Read by ida\(run)")).firstMatch
        let byHal = app.buttons.matching(NSPredicate(format: "identifier == 'readers' AND label == %@", "Read by hal\(run)")).firstMatch
        try await eventually("each under the last message they read") { byIda.exists && byHal.exists }
        let (one, two) = (message("yes, at the usual place").frame, message("and bring the glaze list").frame)
        XCTAssertTrue(one.midY < byIda.frame.midY && byIda.frame.midY < two.midY, "Ida under the first message")
        XCTAssertTrue(two.midY < byHal.frame.midY, "Hal under the second")
        shot("read-up-to")

        // A touch lists who they are, and each leads to who it is.
        byHal.tap()
        let listed = app.buttons.matching(identifier: "reader")
        XCTAssertTrue(listed.firstMatch.waitForExistence(timeout: 15), "the list of who has read it")
        XCTAssertEqual(listed.count, 1)
        XCTAssertTrue(listed.firstMatch.label.contains("hal\(run)"), listed.firstMatch.label)
        shot("readers")
        listed.firstMatch.tap()
        let who = element("person-id")
        XCTAssertTrue(who.waitForExistence(timeout: 30), "who Hal is")
        XCTAssertEqual(who.label, hal.userId)
        XCTAssertFalse(listed.firstMatch.exists, "the list is gone")
        element("person-close").tap()
        XCTAssertTrue(who.waitForNonExistence(timeout: 15), "the conversation again")
    }

    /// Where the user may not write (only moderators may, as in a room for announcements),
    /// the box gives way to a line that says so, before anything is written: by the level the
    /// room asks for the kind of event a message is (`m.room.message`, named), or for every
    /// kind. Answering goes with writing; reacting stays where only messages take a
    /// moderator, and goes where everything does. Made a moderator, she has the box again, as
    /// it happens. As on Android and the web (Element X's advice).
    func testWhereOnlySomeMembersMayWriteALineStandsInTheBoxsPlace() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = try await lab.register("jan\(run)", "jan-secret-1", signedIn: true)
        let kit = try await lab.register("kit\(run)", "kit-secret-1", signedIn: true)
        let room = "Hall \(run)"
        let roomId = try await kit.createRoom(named: room, invite: [me.userId])
        try await me.join(roomId)
        try await kit.send("the kiln is lit", to: roomId)
        /// What it takes to write, put by Kit over the plain API as another client would.
        func levels(_ change: (inout [String: Any]) -> Void) async throws {
            var now = try await kit.state("m.room.power_levels", in: roomId) ?? [:]
            change(&now)
            try await kit.setState("m.room.power_levels", now, in: roomId)
        }

        signIn(lab, "jan\(run)", "jan-secret-1")
        touch(app.buttons["room \(room)"], until: message("the kiln is lit"), "the conversation")
        let composer = element("composer")
        XCTAssertTrue(composer.waitForExistence(timeout: 30), "the box")
        let line = element("may-not-post")
        XCTAssertFalse(line.exists, "no line while she may write")
        /// Whether the message's actions offer what the tests know as `what`; put away again.
        func offers(_ what: String) -> Bool {
            let copy = element("action-copy")
            press(message("the kiln is lit"), until: copy, "the message's actions")
            let there = element(what).exists
            for _ in 0..<3 where copy.exists {
                app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.08)).tap()
                _ = copy.waitForNonExistence(timeout: 5)
            }
            XCTAssertFalse(copy.exists, "the actions put away")
            return there
        }

        // Messages take a moderator, by name: the line in the box's place; no answering, but
        // reacting still.
        try await levels { now in
            var events = now["events"] as? [String: Any] ?? [:]
            events["m.room.message"] = 50
            now["events"] = events
        }
        XCTAssertTrue(line.waitForExistence(timeout: 30), "the line in the box's place")
        XCTAssertTrue(showing("Only some members can write in this conversation.").exists, "in words")
        XCTAssertFalse(composer.exists, "no box")
        XCTAssertFalse(offers("action-reply"), "no answering")
        XCTAssertTrue(offers("react-more"), "reacting still")
        // Everything does: no reacting either.
        try await levels { $0["events_default"] = 50 }
        var reacting = true
        for _ in 0..<20 where reacting {
            reacting = offers("react-more")
            if reacting { try await Task.sleep(for: .milliseconds(500)) }
        }
        XCTAssertFalse(reacting, "no reacting either")
        shot("may-not-post")

        // Made a moderator, she may: the box is back, and what goes with it.
        try await levels { now in
            var users = now["users"] as? [String: Any] ?? [:]
            users[me.userId] = 50
            now["users"] = users
        }
        XCTAssertTrue(composer.waitForExistence(timeout: 30), "the box again")
        XCTAssertFalse(line.exists, "no line")
        XCTAssertTrue(offers("action-reply"), "answering again")
        composer.tap()
        composer.typeText("on my way")
        app.buttons["send"].tap()
        try await eventually("what she wrote, at Kit") { try await kit.messages(in: roomId).contains("on my way") }
    }

    /// A message the server would not take says so; it is sent again when the user says,
    /// or given up. (The server refuses it as the room stops letting her write while it is
    /// on its way: held at the lab proxy until her app shows the line in the box's place.)
    func testAMessageThatWasNotSentIsTriedAgainOrDeleted() async throws {
        guard let proxy = labProxy() else { throw XCTSkip("no lab proxy: run the tests through scripts/ios.sh test") }
        let lab = try Lab()
        let run = Lab.run
        let me = try await lab.register("jan\(run)", "jan-secret-1", signedIn: true)
        let kit = try await lab.register("kit\(run)", "kit-secret-1", signedIn: true)
        let room = "Wheel \(run)"
        let roomId = try await kit.createRoom(named: room, invite: [me.userId])
        try await me.join(roomId)
        try await kit.send("is anyone throwing today?", to: roomId)

        signIn(Lab(through: proxy), "jan\(run)", "jan-secret-1")
        touch(app.buttons["room \(room)"], until: message("is anyone throwing today?"), "the conversation")
        let composer = element("composer")
        func say(_ words: String) {
            composer.tap()
            composer.typeText(words)
            app.buttons["send"].tap()
            XCTAssertTrue(message(words).waitForExistence(timeout: 30), "written: \(words)")
        }
        say("this one goes")
        try await eventually("the first message at Kit") { try await kit.messages(in: roomId).contains("this one goes") }
        XCTAssertFalse(element("not-sent").exists, "nothing unsent")

        // The server refuses what Jan sends, for as long as the test says so: the room
        // lets only those who keep order write, from just after she sent it.
        func sayAsMuted(_ words: String) async throws {
            let held = try await HeldSends.start(proxy, signedInAs: "jan\(run)")
            say(words)
            try await eventually("\(words): held on its way") { try await held.holding() }
            try await kit.letWrite(from: 50, in: roomId)
            XCTAssertTrue(element("may-not-post").waitForExistence(timeout: 30), "the line in the box's place")
            try await held.release()
        }
        try await sayAsMuted("is the kiln on?")
        let unsent = element("not-sent")
        XCTAssertTrue(unsent.waitForExistence(timeout: 60), "said not to be sent")
        XCTAssertTrue(showing("Not sent").exists, "in words")
        XCTAssertTrue(app.buttons["send-again"].exists && app.buttons["send-delete"].exists, "with the two things to do about it")
        // Why, in the app's words for the kind of refusal, then what the server said; not the
        // refusal as the core passes it on ("[403 / M_FORBIDDEN] …"). As on Android and the web.
        notSentWhy(is: "You may not write in this conversation.", serverSaid: "The server said: ")
        shot("not-sent")
        let withServer = try await kit.messages(in: roomId)
        XCTAssertFalse(withServer.contains("is the kiln on?"), "the server did not take it")
        // The server takes messages again, and the user does not wait for the next try.
        try await kit.letWrite(from: 0, in: roomId)
        XCTAssertTrue(composer.waitForExistence(timeout: 30), "the box again")
        app.buttons["send-again"].tap()
        XCTAssertTrue(unsent.waitForNonExistence(timeout: 60), "no longer unsent")
        try await eventually("sent after all") { try await kit.messages(in: roomId).contains("is the kiln on?") }
        XCTAssertTrue(message("is the kiln on?").exists, "and still in the conversation")

        // One that is not wanted any more is given up, and is gone.
        try await sayAsMuted("never mind this one")
        XCTAssertTrue(unsent.waitForExistence(timeout: 60), "the next one, not sent either")
        app.buttons["send-delete"].tap()
        XCTAssertTrue(message("never mind this one").waitForNonExistence(timeout: 30), "given up, and gone")
        XCTAssertFalse(unsent.exists, "nothing unsent any more")
        try await kit.letWrite(from: 0, in: roomId)
        XCTAssertTrue(composer.waitForExistence(timeout: 30), "the box again")
        say("and on we go")
        try await eventually("the conversation goes on") { try await kit.messages(in: roomId).contains("and on we go") }
        let kept = try await kit.messages(in: roomId)
        XCTAssertFalse(kept.contains("never mind this one"), "what was given up never went")
    }

    /// Why a message was not sent is said in the app's language: in Dutch, the words for a
    /// room where only those who keep order may write, then what the server said. As on
    /// Android and the web. (The room stops letting her write while her message is on its
    /// way, held at the lab proxy until her app shows the line in the box's place.)
    func testWhyAMessageWasNotSentIsSaidInTheAppsLanguage() async throws {
        guard let proxy = labProxy() else { throw XCTSkip("no lab proxy: run the tests through scripts/ios.sh test") }
        let lab = try Lab()
        let run = Lab.run
        let me = try await lab.register("jan\(run)", "jan-secret-1", signedIn: true)
        let kit = try await lab.register("kit\(run)", "kit-secret-1", signedIn: true)
        let room = "Wheel \(run)"
        let roomId = try await kit.createRoom(named: room, invite: [me.userId])
        try await me.join(roomId)

        app.launchArguments += ["-AppleLanguages", "(nl)"]
        signIn(Lab(through: proxy), "jan\(run)", "jan-secret-1")
        touch(app.buttons["room \(room)"], until: element("composer"), "the conversation")
        let composer = element("composer")
        let held = try await HeldSends.start(proxy, signedInAs: "jan\(run)")
        composer.tap()
        composer.typeText("staat de oven aan?")
        app.buttons["send"].tap()
        try await eventually("held on its way") { try await held.holding() }
        try await kit.letWrite(from: 50, in: roomId)
        XCTAssertTrue(element("may-not-post").waitForExistence(timeout: 30), "the line in the box's place")
        XCTAssertTrue(showing("Alleen sommige leden kunnen in dit gesprek schrijven.").exists, "in Dutch")
        try await held.release()
        XCTAssertTrue(element("not-sent").waitForExistence(timeout: 60), "said not to be sent")
        XCTAssertTrue(showing("Niet verzonden").exists, "in Dutch")
        notSentWhy(is: "Je mag in dit gesprek niet schrijven.", serverSaid: "De server zei: ")
        XCTAssertTrue(app.buttons["send-again"].exists && app.buttons["send-delete"].exists, "with the two things to do about it")
        shot("not-sent-why-nl")
    }

    /// That the message not sent says why in the words `why`, and under them what the server
    /// said, after `serverSaid`; and nowhere the refusal as the core passes it on.
    private func notSentWhy(is why: String, serverSaid: String) {
        let words = element("not-sent-why")
        XCTAssertTrue(words.waitForExistence(timeout: 15), "why it was not sent")
        XCTAssertEqual(words.label, why, "why, in plain words")
        let detail = element("not-sent-detail")
        XCTAssertTrue(detail.waitForExistence(timeout: 15), "what the server said")
        XCTAssertTrue(detail.label.hasPrefix(serverSaid) && detail.label.count > serverSaid.count + 5,
                      "the server's words, after the app's: \(detail.label)")
        XCTAssertGreaterThanOrEqual(detail.frame.minY, words.frame.maxY - 1, "under the app's words")
        for code in ["M_FORBIDDEN", "[403", "the server returned an error"] {
            XCTAssertFalse(showing(code).exists, "the refusal as the core passes it on: \(code)")
        }
    }

    /// A block of code keeps the lines its writer wrote, and breaks one too long for the
    /// message (all of it in sight, nothing to scroll sideways). A button in the block's top
    /// right corner copies the block, and nothing else of the message, and the toast says so;
    /// a long press on the button is the message's, whose actions copy the one block too. Of
    /// two blocks, each button copies its own, and the actions offer neither. As on the web
    /// and Android.
    func testABlockOfCodeIsCopiedByAButtonInIt() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = try await lab.register("nia\(run)", "nia-secret-1", signedIn: true)
        let oto = try await lab.register("oto\(run)", "oto-secret-1", signedIn: true)
        let room = "Kiln code \(run)"
        let roomId = try await oto.createRoom(named: room, invite: [me.userId])
        try await me.join(roomId)
        let code = "fn fire(kiln: &mut Kiln) {\n"
            + "    let fired = kiln.fire(cone_six, reduction, glaze_blue, glaze_white, kept_for_hours, cooled_slowly);\n"
            + "    log(\"https://example.org/kilns/the-big-one/firings/2026-11-27/cone-six-reduction-glaze-blue-and-white\");\n"
            + "}"
        let short = "fn fire(kiln: &mut Kiln) {\n    let fired = 1;\n    log(2);\n}"
        func written(_ text: String) -> String {
            text.replacingOccurrences(of: "&", with: "&amp;").replacingOccurrences(of: "<", with: "&lt;")
                .replacingOccurrences(of: ">", with: "&gt;").replacingOccurrences(of: "\"", with: "&quot;")
        }
        // (The one with long lines last, where it is in sight whole.)
        try await oto.send("In short, with cone_six:\n\n\(short)",
                           html: "<p>In short, with <code>cone_six</code>:</p><pre><code>\(written(short))\n</code></pre>", to: roomId)
        try await oto.send("Two blocks: first(1); and second(2);",
                           html: "<p>Two blocks:</p><pre><code>first(1);\n</code></pre><p>and</p><pre><code>second(2);\n</code></pre>",
                           to: roomId)
        try await oto.send("The firing, with cone_six:\n\n\(code)",
                           html: "<p>The firing, with <code>cone_six</code>:</p><pre><code class=\"language-rust\">\(written(code))\n</code></pre>",
                           to: roomId)

        signIn(lab, "nia\(run)", "nia-secret-1")
        let open = { self.touch(self.app.buttons["room \(room)"], until: self.message("The firing"), "the conversation") }
        open()
        let firing = message("The firing")
        XCTAssertTrue(firing.waitForExistence(timeout: 30), "the message with the long lines")
        // (Give the grounds a moment to be drawn.)
        try await Task.sleep(for: .seconds(1))
        shot("codeblock")

        // Within the screen, its lines as written, the long ones broken: higher than the
        // same message with short lines, by several lines.
        let screen = app.windows.firstMatch.frame
        XCTAssertLessThanOrEqual(firing.frame.maxX, screen.maxX, "within the screen: \(firing.frame)")
        let inShort = message("In short")
        XCTAssertGreaterThan(firing.frame.height, inShort.frame.height + 80, "the long lines broken: \(firing.frame), \(inShort.frame)")
        let said = firing.label
        let places = ["fn fire", "let fired", "cooled_slowly", "log(", "blue-and-white"].map { said.range(of: $0)?.lowerBound }
        XCTAssertFalse(places.contains(nil), "every line read out: \(said)")
        XCTAssertEqual(places.compactMap { $0 }, places.compactMap { $0 }.sorted(), "in order: \(said)")

        // A button for each block, from the top down; the last in the top right corner of
        // the long block, drawn 32 points.
        let buttons = app.buttons.matching(identifier: "copy-code")
        try await eventually("a button for each block") { buttons.count == 4 }
        func button(_ n: Int) -> XCUIElement {
            (0..<buttons.count).map { buttons.element(boundBy: $0) }.sorted { $0.frame.minY < $1.frame.minY }[n]
        }
        let corner = button(3).frame
        XCTAssertEqual(corner.width, 32, accuracy: 0.5, "drawn 32 across")
        XCTAssertEqual(corner.height, 32, accuracy: 0.5, "and 32 down")
        XCTAssertTrue(firing.frame.contains(corner), "in the message: \(corner) in \(firing.frame)")
        XCTAssertLessThan(firing.frame.maxX - corner.maxX, 20, "at its right: \(corner) in \(firing.frame)")
        XCTAssertLessThan(corner.minY, firing.frame.midY, "at the top of the block: \(corner) in \(firing.frame)")

        // A touch on it copies the block's words as written, and says so; no actions come up.
        button(3).tap()
        XCTAssertTrue(showing("Code copied.").waitForExistence(timeout: 15), "word that it was copied")
        XCTAssertFalse(element("action-copy").exists, "no actions for a touch on the button")
        shot("codeblock-copied")
        XCTAssertEqual(pasted { $0 == code }, code, "the block's words, and only them")
        // (Opened anew, without the keyboard that pasting brought up.)
        back()
        open()

        // Of two blocks, each button copies its own.
        button(1).tap()
        XCTAssertEqual(pasted { $0 == "first(1);" }, "first(1);", "the first of two")
        back()
        open()

        // A long press on the button is the message's: its actions, which copy the block too.
        press(button(3), until: element("action-copy-code"), "the message's actions, from a long press on the button")
        XCTAssertTrue(element("action-copy").exists, "the message's own actions")
        element("action-copy-code").tap()
        XCTAssertTrue(showing("Code copied.").waitForExistence(timeout: 15), "word that it was copied")
        XCTAssertEqual(pasted { $0 == code }, code, "the one block, from the actions")
        back()
        open()

        button(2).tap()
        XCTAssertEqual(pasted { $0 == "second(2);" }, "second(2);", "the second of two")
        back()
        open()
        // Where there are two, the actions copy neither by itself.
        press(message("Two blocks"), until: element("action-copy"), "the actions of the message with two blocks")
        XCTAssertFalse(element("action-copy-code").exists, "no one block to copy")
    }

    /// Code among words copies itself, as there is no room for a button beside it in a
    /// sentence: a touch on it copies its words as written, and the
    /// toast says so; a long press on it is the message's, whose actions come up, and copies
    /// nothing. As on the web and Android. (From iOS 18 on: see `codeScheme`.)
    func testCodeAmongWordsIsCopiedByATouch() async throws {
        guard #available(iOS 18, *) else { throw XCTSkip("code among words copies itself from iOS 18 on") }
        let lab = try Lab()
        let run = Lab.run
        let me = try await lab.register("pia\(run)", "pia-secret-1", signedIn: true)
        let rex = try await lab.register("rex\(run)", "rex-secret-1", signedIn: true)
        let room = "Kiln words \(run)"
        let roomId = try await rex.createRoom(named: room, invite: [me.userId])
        try await me.join(roomId)
        let glazed = "glaze <blue> & white"
        // (After another of the same sender's: no name over it, only the code and its time.)
        try await rex.send("The glaze for tomorrow:", to: roomId)
        try await rex.send(glazed, html: "<p><code>glaze &lt;blue&gt; &amp; white</code></p>", to: roomId)

        signIn(lab, "pia\(run)", "pia-secret-1")
        touch(app.buttons["room \(room)"], until: message(glazed), "the conversation")
        let said = message(glazed)
        XCTAssertTrue(said.waitForExistence(timeout: 30), "the message of code")
        // (Give the grounds a moment to be drawn.)
        try await Task.sleep(for: .seconds(1))
        shot("inline-code")
        // A place on the code: `x` points in from the start of the message, half way down.
        func onTheCode(_ x: CGFloat) -> XCUICoordinate {
            said.coordinate(withNormalizedOffset: .zero).withOffset(CGVector(dx: x, dy: said.frame.height / 2))
        }
        let copied = showing("Code copied.")
        let actions = element("action-copy")

        // A long press on it is the message's: its actions, and nothing copied.
        for _ in 0..<3 where !actions.exists {
            notNowToSavingThePassword(seconds: 0)
            onTheCode(60).press(forDuration: 1)
            _ = actions.waitForExistence(timeout: 8)
        }
        shot("inline-code-held")
        XCTAssertTrue(actions.exists, "the message's actions, from a long press on its code")
        XCTAssertFalse(copied.exists, "nothing copied by the long press")
        // (Put away by a touch over the sheet, as the other tests of a message's actions do.)
        for _ in 0..<3 where actions.exists {
            app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.08)).tap()
            _ = actions.waitForNonExistence(timeout: 5)
        }
        XCTAssertFalse(actions.exists, "the actions put away")

        // A touch on it copies its words as written, and says so; no actions come up.
        for x in [60.0, 40, 90] where !copied.exists {
            onTheCode(x).tap()
            _ = copied.waitForExistence(timeout: 5)
        }
        XCTAssertTrue(copied.exists, "word that it was copied")
        XCTAssertFalse(actions.exists, "no actions for a touch on it")
        shot("inline-code-copied")
        XCTAssertEqual(pasted { $0 == glazed }, glazed, "its words, as written")
    }

    /// What its writer hid (a spoiler) is kept from everyone alike until it is opened: who
    /// hears the screen read is told that something is hidden, and not its words, which were
    /// only drawn in the colour of their cover. A touch opens it, or an action VoiceOver
    /// offers, one for each (`--tell-actions`, ToldForTests.swift); then its words are read as
    /// any other. All of it is covered, also someone named in it and code. As on the web and
    /// Android.
    func testWhatAMessageHidesIsNotReadOutUntilItIsOpened() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = try await lab.register("ivy\(run)", "ivy-secret-1", signedIn: true)
        let leo = try await lab.register("leo\(run)", "leo-secret-1", signedIn: true)
        let room = "Endings \(run)"
        let roomId = try await leo.createRoom(named: room, invite: [me.userId])
        try await me.join(roomId)
        // (After another of the same sender's: no name over them, only their words and time.)
        try await leo.send("For tomorrow:", to: roomId)
        try await leo.send("Helper: ask @leo\(run) for cone_six",
                           html: "<p>Helper: <span data-mx-spoiler>ask <a href=\"https://matrix.to/#/\(leo.userId)\">@leo\(run)</a> for <code>cone_six</code></span></p>",
                           to: roomId)
        try await leo.send("The ending: the red pot survives. And the thief is Oskar, see https://example.org/thief, or so they say.",
                           html: "<p>The ending: <span data-mx-spoiler>the <span data-mx-color=\"#ff0000\">red</span> <b>pot</b> survives</span>. "
                               + "And the thief is <span data-mx-spoiler=\"who\"><i>Oskar</i>, see "
                               + "<a href=\"https://example.org/thief\">the <code>proof</code></a></span>, or so they say.</p>",
                           to: roomId)

        app.launchArguments += ["--tell-actions", "Show hidden text"]
        signIn(lab, "ivy\(run)", "ivy-secret-1")
        touch(app.buttons["room \(room)"], until: message("The ending"), "the conversation")
        let ending = message("The ending")
        XCTAssertTrue(ending.waitForExistence(timeout: 30), "the message with two things hidden")
        still(ending)
        shot("hidden-covered")

        /// Which of `words` are anywhere in what iOS tells of the messages on the screen, and
        /// of all that is in them.
        func told(_ words: [String]) throws -> [String] {
            func all(_ one: XCUIElementSnapshot) -> [String] {
                [one.label, one.title, one.value as? String ?? "", one.placeholderValue ?? ""] + one.children.flatMap(all)
            }
            func messages(_ one: XCUIElementSnapshot) -> [XCUIElementSnapshot] {
                one.identifier == "message" ? [one] : one.children.flatMap(messages)
            }
            let said = messages(try app.snapshot()).flatMap(all).joined(separator: "\n")
            return words.filter { said.contains($0) }
        }
        let first = ["the red", "survives"], second = ["Oskar", "see the", "proof", "example.org"], helper = ["ask ", "cone_six"]
        XCTAssertEqual(try told(first + second + helper), [], "hidden words told to VoiceOver")
        XCTAssertTrue(ending.label.contains("The ending: hidden text. And the thief is (who) hidden text, or so they say."), "what is read out: \(ending.label)")
        XCTAssertTrue(message("Helper").label.contains("Helper: hidden text"), "of the other: \(message("Helper").label)")

        // What can be done with them: each thing that is hidden can be shown. (iOS has a
        // message's actions in an order of its own.)
        let actions = element("actions-told")
        func offered(on words: String) -> [String] {
            let line = actions.label.split(separator: "\n").first { $0.contains(words) }.map(String.init) ?? ""
            return (line.components(separatedBy: " -> ").last ?? "").components(separatedBy: " | ").filter { $0.contains("hidden text") }.sorted()
        }
        try await eventually("an action for each of the two: \(actions.label)") {
            offered(on: "The ending") == ["Show hidden text, 1 of 2", "Show hidden text, 2 of 2"]
        }
        XCTAssertEqual(offered(on: "Helper"), ["Show hidden text"], "one for the one")

        // A touch on the first opens that one, and it alone; the message stays as large as it was.
        let before = ending.frame.size
        for x in [160.0, 130, 190] where !ending.label.contains("survives") {
            ending.coordinate(withNormalizedOffset: .zero).withOffset(CGVector(dx: x, dy: 18)).tap()
            try await Task.sleep(for: .seconds(2))
        }
        shot("hidden-one-opened")
        XCTAssertTrue(ending.label.contains("The ending: the red pot survives. And the thief is (who) hidden text, or so they say."),
                      "what is read out then: \(ending.label)")
        XCTAssertEqual(try told(second + helper), [], "the others still covered")
        XCTAssertEqual(ending.frame.height, before.height, accuracy: 1, "as high as it was covered")

        // The action opens the first that is left (the helper's); done again, the other.
        for (words, what) in [("cone_six", "the helper"), ("Oskar, see the", "the thief")] {
            actions.tap()
            try await eventually("\(what), opened by VoiceOver's action") { try told([words]) == [words] }
        }
        shot("hidden-opened")
        try await eventually("no action left") { offered(on: "The ending").isEmpty && offered(on: "Helper").isEmpty }
    }

    /// A long press on an address among a message's words is the message's, as one on code
    /// among them is (above): its actions come up, and the address is not followed. A touch
    /// on it still follows it, out of the app (Safari). As on the web and Android. (The long
    /// press was taken for a touch: Safari opened the address, and no actions came, on both
    /// lab servers, 4 December 2026.)
    func testALongPressOnALinkAmongTheWordsIsTheMessages() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = try await lab.register("pia\(run)", "pia-secret-1", signedIn: true)
        let rex = try await lab.register("rex\(run)", "rex-secret-1", signedIn: true)
        let room = "Kiln links \(run)"
        let roomId = try await rex.createRoom(named: room, invite: [me.userId])
        try await me.join(roomId)
        let address = "https://kiln.example.org/glaze"
        // (After another of the same sender's: no name over it, only the address and its time.)
        try await rex.send("The notes for tomorrow:", to: roomId)
        try await rex.send(address, to: roomId)

        signIn(lab, "pia\(run)", "pia-secret-1")
        touch(app.buttons["room \(room)"], until: message(address), "the conversation")
        let said = message(address)
        XCTAssertTrue(said.waitForExistence(timeout: 30), "the message of an address")
        still(said)
        shot("link-words")
        // A place on the address: `x` points in from the start of the message, half way down.
        func onTheLink(_ x: CGFloat) -> XCUICoordinate {
            said.coordinate(withNormalizedOffset: .zero).withOffset(CGVector(dx: x, dy: said.frame.height / 2))
        }
        let actions = element("action-copy")

        // A long press on it is the message's: its actions, and the address not followed.
        for _ in 0..<3 where !actions.exists {
            notNowToSavingThePassword(seconds: 0)
            onTheLink(60).press(forDuration: 1)
            _ = actions.waitForExistence(timeout: 8)
        }
        shot("link-held")
        XCTAssertTrue(actions.exists, "the message's actions, from a long press on its address")
        XCTAssertEqual(app.state, .runningForeground, "the address not followed by the long press")
        // (Put away by a touch over the sheet, as the other tests of a message's actions do.)
        for _ in 0..<3 where actions.exists {
            app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.08)).tap()
            _ = actions.waitForNonExistence(timeout: 5)
        }
        XCTAssertFalse(actions.exists, "the actions put away")

        // A touch on it follows it: out of the app, to Safari.
        let safari = XCUIApplication(bundleIdentifier: "com.apple.mobilesafari")
        onTheLink(60).tap()
        XCTAssertTrue(safari.wait(for: .runningForeground, timeout: 30), "the address followed, in Safari")
        shot("link-followed")
        app.activate()
    }

    /// A link to a room or to a message leads there inside the app: to a message at hand,
    /// to a room one is not in after asking, and to a message far back in another room. The
    /// message a link leads to is pointed out: alone on the tertiary container, and said to
    /// VoiceOver, until she scrolls it out of sight or writes. Gone on from there to another
    /// message at hand (one pinned), that one is marked, and the first is not.
    func testLinksToRoomsAndMessagesAreFollowedInTheApp() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = try await lab.register("lea\(run)", "lea-secret-1", signedIn: true)
        let max = try await lab.register("max\(run)", "max-secret-1", signedIn: true)
        let (wheel, archive, glaze) = ("Wheel \(run)", "Archive \(run)", "Glaze \(run)")
        let alias = "#glaze-and-slip-for-the-long-winter-\(run):\(max.server)"
        // A room she is not in, with an address; one she is in, with a message far back.
        let glazeId = try await max.createPublicRoom(named: glaze, alias: "glaze-and-slip-for-the-long-winter-\(run)")
        try await max.send("welcome to the glaze room", to: glazeId)
        let archiveId = try await max.createRoom(named: archive, invite: [me.userId])
        try await me.join(archiveId)
        let rule = try await max.send("the kiln rules are on the door", to: archiveId)
        // (Further back than the conversation loads by itself and looks for a message: a
        // page of 30 for as long as its top is in sight, and two more. With 110 after it,
        // the message was found at hand once messages had their time beside their words,
        // and more of them stood on the screen, 24 November 2026.)
        for n in 1...200 { try await max.send("crate \(n) is unpacked", to: archiveId) }
        // And the room the links are said in: one to a message of its own a little way
        // back (words that are a link, as formatting has them), one to the room, one to
        // the far message.
        let wheelId = try await max.createRoom(named: wheel, invite: [me.userId])
        try await me.join(wheelId)
        let word = try await max.send("a word to come back to", to: wheelId)
        var turn = ""
        for n in 1...40 {
            let id = try await max.send("turn \(n) of the wheel", to: wheelId)
            if n == 20 { turn = id }
        }
        // One of the turns pinned there.
        try await max.setState("m.room.pinned_events", ["pinned": [turn]], in: wheelId)
        let toWord = "https://matrix.to/#/\(wheelId)/\(word)"
        let sentence = "as was said a good while ago in this very room, and is worth reading once more before the next firing"
        try await max.send(sentence, html: "<a href=\"\(toWord)\">\(sentence)</a>", to: wheelId)
        let toGlaze = "https://matrix.to/#/\(alias)"
        try await max.send(toGlaze, to: wheelId)
        let toRule = "https://matrix.to/#/\(archiveId)/\(rule)"
        try await max.send(toRule, to: wheelId)

        signIn(lab, "lea\(run)", "lea-secret-1")
        touch(app.buttons["room \(wheel)"], until: message(toRule), "the conversation with the links")
        let composer = element("composer")
        let toLatest = app.buttons["to-latest"]

        // To a message of this room that is at hand: brought into view where she is, and
        // marked: it alone, still a while later.
        let said = message("a word to come back to")
        XCTAssertFalse(said.isHittable, "out of sight before")
        follow(message("as was said a good while ago"), "the message the link names, in sight") {
            said.isHittable
        }
        XCTAssertTrue(element("looking").waitForNonExistence(timeout: 30), "no longer looked for")
        XCTAssertFalse(toLatest.exists, "in the conversation as it goes on")
        XCTAssertTrue(composer.exists, "with its box")
        try await eventually("the message the link names, marked") { linked() == ["a word to come back to"] }
        XCTAssertTrue(onTheMark(said), "on the tertiary container")
        XCTAssertFalse(onTheMark(message("turn 1 of the wheel")), "the one after it, not")
        shot("link-to-message-here")
        shot("linked-message-light")
        try await Task.sleep(for: .seconds(3))
        XCTAssertEqual(linked(), ["a word to come back to"], "still marked")
        // Scrolled out of sight, it is no longer marked, also when it is back in sight.
        for _ in 0..<12 where !message(toRule).isHittable { app.swipeUp(velocity: .fast) }
        XCTAssertFalse(said.isHittable, "scrolled away from")
        for _ in 0..<12 where !said.isHittable { app.swipeDown(velocity: .slow) }
        XCTAssertTrue(said.isHittable, "back in sight")
        try await eventually("no longer marked") { linked().isEmpty && !onTheMark(said) }
        // Gone to again, and then she writes: the mark goes too. (At the end, where the link
        // is wholly in sight: a message just under the edge counts as hittable.)
        for _ in 0..<12 where !message(toRule).isHittable { app.swipeUp(velocity: .fast) }
        follow(message("as was said a good while ago"), "the message the link names, again") { linked() == ["a word to come back to"] }
        composer.tap()
        composer.typeText("o")
        try await eventually("the mark gone as she writes") { linked().isEmpty }
        composer.typeText(XCUIKeyboardKey.delete.rawValue)
        // The keyboard down again, with a drag down over the conversation on into the
        // keyboard. (A drag that ends over the box leaves it up; the swipes after it began on
        // the box then, at the window's middle and 100 points under it, and moved nothing:
        // the box takes a touch over all of it.)
        let keyboard = app.keyboards.firstMatch
        for _ in 0..<3 where keyboard.exists {
            app.windows.firstMatch.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.35))
                .press(forDuration: 0.1, thenDragTo: app.windows.firstMatch.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.85)))
            _ = keyboard.waitForNonExistence(timeout: 5)
        }
        XCTAssertFalse(keyboard.exists, "the keyboard down")
        for _ in 0..<12 where !message(toRule).isHittable { app.swipeUp(velocity: .fast) }

        // Gone on from the marked message to another at hand, the pinned turn twenty further
        // on: as the first goes out of sight, the turn is the one marked, and stays so.
        follow(message("as was said a good while ago"), "the message the link names, once more") { linked() == ["a word to come back to"] }
        let pinnedBar = app.buttons["pinned-open"]
        XCTAssertTrue(pinnedBar.waitForExistence(timeout: 60), "the bar of what is pinned")
        XCTAssertEqual(linked(), ["a word to come back to"], "marked as the pinned turn is gone to")
        pinnedBar.tap()
        let pinnedTurn = app.buttons.matching(identifier: "pinned-message").firstMatch
        XCTAssertTrue(pinnedTurn.waitForExistence(timeout: 30), "the pinned turn, listed")
        pinnedTurn.tap()
        let turned = message("turn 20 of the wheel")
        try await eventually("the pinned turn in sight") { turned.isHittable }
        try await eventually("the pinned turn marked, alone") { linked() == ["turn 20 of the wheel"] }
        XCTAssertFalse(said.isHittable, "the message the link names, out of sight")
        try await Task.sleep(for: .seconds(2))
        XCTAssertEqual(linked(), ["turn 20 of the wheel"], "still the pinned turn, alone")
        XCTAssertTrue(onTheMark(turned), "the pinned turn on the tertiary container")
        for _ in 0..<12 where !message(toRule).isHittable { app.swipeUp(velocity: .fast) }

        // To a room she is not in: asked first, with what the room is.
        let join = app.buttons["link-join"]
        follow(message(toGlaze), "the question before joining") { join.exists }
        XCTAssertTrue(showing("Join this room?").exists, "the question")
        let preview = element("room-preview")
        let leads = showing("The link leads to \(alias), a room you are not in.")
        XCTAssertTrue(preview.waitForExistence(timeout: 30) || leads.exists, "what the room is, or where the link leads")
        if preview.exists { XCTAssertTrue(preview.label.contains(glaze), "the room by its name: \(preview.label)") }
        shot("link-join")
        app.buttons["link-cancel"].tap()
        XCTAssertTrue(join.waitForNonExistence(timeout: 15), "the question gone")
        XCTAssertTrue(composer.exists, "still in the conversation")
        let joinedBefore = try await max.joined(in: glazeId)
        XCTAssertFalse(joinedBefore.contains(me.userId), "and not in the room")
        // Asked again, and joined: the room is opened.
        follow(message(toGlaze), "the question, once more") { join.exists }
        XCTAssertEqual(join.label, "Join")
        join.tap()
        XCTAssertTrue(message("welcome to the glaze room").waitForExistence(timeout: 60), "the room, joined and opened")
        XCTAssertTrue(element("room-title").label.contains(glaze), element("room-title").label)
        try await eventually("in the room, at the server") { try await max.joined(in: glazeId).contains(me.userId) }
        shot("link-joined")

        // To a message far back in another room she is in: the room is opened at it. (By
        // night from here, as the settings choose it.)
        let row = app.buttons["room \(wheel)"]
        for _ in 0..<3 where !row.exists {
            back()
            _ = row.waitForExistence(timeout: 5)
        }
        openSettings("appearance")
        let appearance = app.segmentedControls["appearance"]
        reach(appearance, "the choice of light or dark")
        appearance.buttons["Dark"].tap()
        closeAccount()
        touch(row, until: message(toRule), "the conversation with the links, again")
        follow(message(toRule), "an older part of the room the link leads to", patience: 20) { toLatest.exists }
        XCTAssertTrue(element("room-title").label.contains(archive), "the other room: \(element("room-title").label)")
        let found = message("the kiln rules are on the door")
        XCTAssertTrue(found.waitForExistence(timeout: 30), "the message the link names")
        try await eventually("in sight") { found.isHittable }
        XCTAssertFalse(message("crate 200 is unpacked").exists, "the latest is not there")
        XCTAssertFalse(join.exists, "nothing asked: she is in that room")
        // Marked there the same way, by night.
        try await eventually("the far message, marked") { linked() == ["the kiln rules are on the door"] }
        XCTAssertLessThan(colour(at: CGPoint(x: 3, y: found.frame.midY)).red, 90, "drawn by night")
        XCTAssertTrue(onTheMark(found), "on the tertiary container by night")
        shot("link-to-message-elsewhere")
        shot("linked-message-dark")
        toLatest.tap()
        XCTAssertTrue(composer.waitForExistence(timeout: 30), "the conversation as it goes on")
        XCTAssertTrue(message("crate 200 is unpacked").waitForExistence(timeout: 30), "its latest message")
        XCTAssertTrue(linked().isEmpty, "nothing marked at the latest")
    }

    /// What the messages in sight say that say they are the one a link (or a search, or
    /// what is pinned) led to: of those this test looks for.
    private func linked() -> [String] {
        app.descendants(matching: .any)
            .matching(NSPredicate(format: "identifier == 'message' AND label CONTAINS %@", "Linked message"))
            .allElementsBoundByIndex
            .map { one in
                ["a word to come back to", "the kiln rules are on the door", "turn 20 of the wheel"].first { one.label.contains($0) } ?? one.label
            }
    }

    /// Whether the ground of `said` is the theme's tertiary container, by day or by night
    /// (smaltino's own theme, gold: Theme.swift): looked for along a line through its foot.
    private func onTheMark(_ said: XCUIElement) -> Bool {
        guard said.exists else { return false }
        let picture = XCUIScreen.main.screenshot().image
        let frame = said.frame
        let y = frame.maxY - 8
        let marks = [(0xD3, 0xEA, 0xBD), (0x37, 0x4A, 0x29)]
        var on = 0
        for x in stride(from: frame.minX, to: frame.maxX, by: 2) {
            let seen = colour(at: CGPoint(x: x, y: y), in: picture)
            if marks.contains(where: { abs($0.0 - seen.red) <= 4 && abs($0.1 - seen.green) <= 4 && abs($0.2 - seen.blue) <= 4 }) { on += 1 }
        }
        return on >= 10
    }

    // MARK: Helpers

    /// The mark by the message that says `words`, while messages are being chosen.
    private func choose(_ words: String) -> XCUIElement {
        app.buttons.matching(NSPredicate(format: "identifier == 'choose' AND label == %@", "Choose: \(words)")).firstMatch
    }

    /// Puts what can be done with a message away again, with a touch beside it.
    private func putAway(_ action: XCUIElement) {
        for _ in 0..<3 where action.exists {
            app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.08)).tap()
            _ = action.waitForNonExistence(timeout: 5)
        }
        XCTAssertFalse(action.exists, "what can be done with the message, put away")
    }

    /// Touches the link that `said` is (a message that is a link and nothing else, or words
    /// that are one link: its middle is the link), until it `led` where it leads.
    private func follow(_ said: XCUIElement, _ what: String, patience: TimeInterval = 10, until led: () -> Bool) {
        XCTAssertTrue(said.waitForExistence(timeout: 30), "the message with the link")
        for height in [0.5, 0.3, 0.7] {
            notNowToSavingThePassword(seconds: 0)
            // (Out of reach, the touch before it led somewhere after all.)
            guard said.exists, said.isHittable else { break }
            said.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: height)).tap()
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

    /// What was copied, pasted into the box and taken out of it again: once it is `wanted`
    /// (a link, unless said otherwise), or as it is after ten seconds.
    private func pasted(_ wanted: (String) -> Bool = { $0.hasPrefix("http") }) -> String {
        let composer = element("composer")
        composer.tap()
        composerHolds("", "an empty box before pasting")
        let paste = app.menuItems["Paste"]
        for _ in 0..<3 where !paste.exists {
            composer.press(forDuration: 1.2)
            _ = paste.waitForExistence(timeout: 5)
        }
        XCTAssertTrue(paste.exists, "the way to paste")
        paste.tap()
        var held = ""
        for _ in 0..<20 {
            held = composer.value as? String ?? ""
            if wanted(held) { break }
            Thread.sleep(forTimeInterval: 0.5)
        }
        // A character left here becomes a draft on leaving the room. Allow a
        // couple of spare backspaces as in ComposerTests, then check the box.
        if !held.isEmpty {
            composer.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: held.utf16.count + 2))
        }
        composerHolds("", "no pasted text left as a draft")
        return held
    }

    /// Waits until `words`, written in the app, is with the server, and gives its event ID.
    private func sent(_ words: String, in roomId: String, seenBy other: Someone) async throws -> String {
        XCTAssertTrue(message(words).waitForExistence(timeout: 30), "written: \(words)")
        var eventId = ""
        try await eventually("with the server: \(words)") {
            guard let event = try await other.events(in: roomId).first(where: { said($0) == words }) else { return false }
            eventId = event["event_id"] as? String ?? ""
            return !eventId.isEmpty
        }
        return eventId
    }
}

/// What a message event says.
private func said(_ event: [String: Any]) -> String? {
    (event["content"] as? [String: Any])?["body"] as? String
}

private func part(_ text: String) -> String {
    text.addingPercentEncoding(withAllowedCharacters: .alphanumerics.union(CharacterSet(charactersIn: "-._~")))!
}

extension Someone {
    /// Corrects a message of this account's own: new words in place of the old.
    func correct(_ eventId: String, to words: String, in roomId: String) async throws {
        _ = try await lab.call("PUT", "/_matrix/client/v3/rooms/\(part(roomId))/send/m.room.message/\(UUID().uuidString)", [
            "msgtype": "m.text", "body": "* \(words)",
            "m.new_content": ["msgtype": "m.text", "body": words],
            "m.relates_to": ["rel_type": "m.replace", "event_id": eventId],
        ], token: token)
    }

    /// Says that this account has read the room up to an event.
    func hasRead(upTo eventId: String, in roomId: String) async throws {
        _ = try await lab.call("POST", "/_matrix/client/v3/rooms/\(part(roomId))/receipt/m.read/\(part(eventId))", [:], token: token)
    }

    /// The events the room keeps pinned, in the order they were pinned.
    func pinnedEvents(in roomId: String) async throws -> [String] {
        try await state("m.room.pinned_events", in: roomId)?["pinned"] as? [String] ?? []
    }

    /// Lets only those of at least `level` write in the room (0: everyone in it).
    func letWrite(from level: Int, in roomId: String) async throws {
        var levels = try await state("m.room.power_levels", in: roomId) ?? [:]
        levels["events_default"] = level
        try await setState("m.room.power_levels", levels, in: roomId)
    }
}
