import XCTest

/// Sending a photo from the library: smaller, with words under it; and looking at it.
/// (scripts/ios.sh puts ios/TestMedia/Kiln.jpg, 3000 by 2000 pixels, in the simulator's
/// library.) What a picture and a video tell of themselves.
final class MediaTests: AppTest {
    /// The same two items in both directions. Ignore the document in between, and
    /// keep the direction of a swipe even on the page that lists the newest first.
    func testSwipeBetweenRoomPicturesAndVideos() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "terri\(run)"
        try await lab.register(me, "terri-secret-1")
        let ben = try await lab.register("ben\(run)", "ben-secret-1", signedIn: true)
        let room = "Clay videos \(run)"
        let roomId = try await ben.createRoom(named: room, invite: ["@\(me):\(ben.server)"])
        try await ben.sendFile(pngOf(.orange, width: 64, height: 48), named: "tile.png", mime: "image/png", as: "m.image",
                               info: ["w": 64, "h": 48], to: roomId)
        try await ben.sendFile(Data("notes".utf8), named: "recipe.txt", mime: "text/plain", as: "m.file", to: roomId)
        try await ben.sendFile(glazeFilm, named: "kiln.mp4", mime: "video/mp4", as: "m.video",
                               info: ["w": 64, "h": 48, "duration": 1000], to: roomId)
        try await ben.send("the firing is over", to: roomId)
        signIn(lab, me, "terri-secret-1")
        expandSection("Invites")
        tap(app.buttons["accept \(room)"], until: message("the firing is over"), "the latest message")

        let video = app.descendants(matching: .any)
            .matching(NSPredicate(format: "identifier == 'media' AND label CONTAINS '0:01'")).firstMatch
        let clip = element("video-alone"), picture = element("picture-alone")
        let previous = element("media-previous"), next = element("media-next")
        XCTAssertTrue(video.waitForExistence(timeout: 30))
        video.tap()
        XCTAssertTrue(clip.waitForExistence(timeout: 30), "the latest video")
        XCTAssertEqual(previous.label, "Previous picture or video")
        XCTAssertEqual(next.label, "Next picture or video")
        XCTAssertTrue(previous.isEnabled)
        XCTAssertFalse(next.isEnabled)
        shot("viewer-video")
        app.swipeLeft()
        XCTAssertTrue(clip.exists, "no wrapping to the first picture")
        app.swipeRight()
        XCTAssertTrue(picture.waitForExistence(timeout: 30), "the earlier picture, skipping the document")
        XCTAssertEqual(picture.label, "tile.png, full size")
        XCTAssertFalse(previous.isEnabled)
        XCTAssertTrue(next.isEnabled)
        shot("viewer-picture")
        picture.doubleTap()
        app.swipeLeft()
        XCTAssertTrue(picture.exists, "a zoomed picture pans")
        app.doubleTap()
        app.swipeLeft()
        XCTAssertTrue(clip.waitForExistence(timeout: 30), "the video again")
        element("picture-details").tap()
        XCTAssertTrue(element("detail-file-name").waitForExistence(timeout: 10))
        XCTAssertEqual(element("detail-file-name").value as? String, "kiln.mp4")
        element("details-close").tap()
        XCTAssertTrue(element("detail-file-name").waitForNonExistence(timeout: 10))
        XCTAssertEqual(element("picture-close").label, "Back to \(room)")
        element("picture-close").tap()
        XCTAssertTrue(video.waitForExistence(timeout: 10), "the original conversation")

        tap(app.buttons["room-title"], until: element("files-row"), "the room's info")
        let files = app.descendants(matching: .any).matching(identifier: "room-file")
        tap(element("files-row"), until: files.firstMatch, "the files")
        let oldest = files.element(boundBy: 2)
        XCTAssertTrue(oldest.waitForExistence(timeout: 30))
        XCTAssertTrue(oldest.label.contains("tile.png"))
        oldest.tap()
        XCTAssertTrue(picture.waitForExistence(timeout: 30))
        next.tap()
        XCTAssertTrue(clip.waitForExistence(timeout: 30), "forward to the video from Files")
        previous.tap()
        XCTAssertTrue(picture.waitForExistence(timeout: 30))
        picture.swipeDown()
        XCTAssertTrue(picture.waitForNonExistence(timeout: 10), "a vertical swipe still closes the viewer")
        XCTAssertTrue(oldest.exists, "back on the files page")

        // As squares, without the document between them, the latest first; from the first the
        // viewer has the earlier picture on its left and nothing on its right.
        let squares = app.buttons.matching(identifier: "file-square")
        tap(app.segmentedControls["files-which"].buttons["Pictures and videos"], until: squares.element(boundBy: 1), "both squares")
        XCTAssertEqual(squares.count, 2)
        let movie = squares.element(boundBy: 0), still = squares.element(boundBy: 1)
        XCTAssertTrue(movie.label.contains("Video") && movie.label.contains("kiln.mp4"), movie.label)
        XCTAssertTrue(still.label.contains("Picture") && still.label.contains("tile.png"), still.label)
        XCTAssertEqual(movie.frame.midY, still.frame.midY, accuracy: 1)
        settle()
        shot("files-squares-video")
        tap(movie, until: clip, "the video from its square")
        XCTAssertTrue(previous.isEnabled)
        XCTAssertFalse(next.isEnabled)
        previous.tap()
        XCTAssertTrue(picture.waitForExistence(timeout: 30))
        XCTAssertEqual(picture.label, "tile.png, full size")
    }

    /// Several files sent as one message (MSC4274) stand among the room's files each by itself, in
    /// their order; what is looked at from there says what was said of them all, and it alone is
    /// forwarded; and from a file that is no picture there is a way to the message it came with.
    func testFilesSentAsOneMessageStandEachAmongTheFiles() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "wina\(run)"
        let mine = try await lab.register(me, "wina-secret-1", signedIn: true)
        let notes = "Harbour notes \(run)", room = "Harbour \(run)"
        let notesId = try await mine.createRoom(named: notes, invite: [])
        let roomId = try await mine.createRoom(named: room, invite: [])
        let before = try await mine.sendFile(pngOf(.orange, width: 64, height: 48), named: "before.png", mime: "image/png", as: "m.image",
                                             info: ["w": 64, "h": 48], to: roomId)
        let sent = try await mine.events(in: roomId).first { $0["event_id"] as? String == before }
        let address = try XCTUnwrap(sent.flatMap { content($0)["url"] as? String }, "the address of a picture at the server")
        func one(_ kind: String, _ name: String) -> [String: Any] {
            ["itemtype": kind, "body": name, "url": address, "info": ["mimetype": "image/png", "w": 64, "h": 48] as [String: Any]]
        }
        let together = try await mine.sendEvent("m.room.message", [
            "msgtype": "dm.filament.gallery", "body": "the harbour, twice",
            "itemtypes": [one("m.image", "morning.png"), one("m.image", "evening.png"), one("m.file", "tides.pdf")],
        ], to: roomId)
        signIn(lab, me, "wina-secret-1")
        tap(app.buttons["room \(room)"], until: app.buttons["room-title"], "the conversation")
        XCTAssertTrue(showing("the harbour, twice").waitForExistence(timeout: 30), "what was said of them all")

        tap(app.buttons["room-title"], until: element("files-row"), "the room's info")
        let files = app.descendants(matching: .any).matching(identifier: "room-file")
        tap(element("files-row"), until: files.element(boundBy: 3), "each file a row")
        let names = ["morning.png", "evening.png", "tides.pdf", "before.png"]
        let listed = files.allElementsBoundByIndex.map(\.label)
        XCTAssertEqual(listed.count, names.count, "\(listed)")
        for (row, name) in zip(listed, names) { XCTAssertTrue(row.contains(name), "\(name) in its place: \(listed)") }
        shot("files-together")

        // Looked at, they go by in their order, after what was sent before them.
        let picture = element("picture-alone")
        files.element(boundBy: 1).tap()
        XCTAssertTrue(picture.waitForExistence(timeout: 30))
        XCTAssertEqual(picture.label, "evening.png, full size")
        XCTAssertEqual(element("picture-caption").label, "the harbour, twice")
        for (way, name) in [("media-previous", "morning.png"), ("media-previous", "before.png"), ("media-next", "morning.png"), ("media-next", "evening.png")] {
            element(way).tap()
            try await eventually(name) { picture.exists && picture.label == "\(name), full size" }
        }
        element("picture-more").tap()
        let there = element("forward-to \(notes)")
        tap(element("picture-forward"), until: there, "where to")
        there.tap()
        element("send-to").tap()
        XCTAssertTrue(element("sent-done").waitForExistence(timeout: 15))
        try await eventually("it alone went there") {
            try await mine.events(in: notesId).filter { $0["type"] as? String == "m.room.message" }
                .map { "\(content($0)["msgtype"] ?? "") \(content($0)["body"] ?? "")" } == ["m.image evening.png"]
        }
        element("sent-done").tap()
        XCTAssertTrue(element("sent-done").waitForNonExistence(timeout: 10))
        element("picture-close").tap()
        XCTAssertTrue(picture.waitForNonExistence(timeout: 15), "the files again")

        // From the file that is no picture to the message it came with.
        app.descendants(matching: .any).matching(NSPredicate(
            format: "identifier == 'file-in-conversation' AND label CONTAINS 'tides.pdf'")).firstMatch.tap()
        // (A message with a button for each of its files is said part by part.)
        let marked = app.descendants(matching: .any).matching(identifier: "message")
            .containing(NSPredicate(format: "identifier == 'linked' AND label == 'Linked message'"))
            .containing(NSPredicate(format: "label == 'the harbour, twice'")).firstMatch
        XCTAssertTrue(marked.waitForExistence(timeout: 30), "their message, marked (\(together))")
    }

    /// What can be done with a picture or video that is looked at, under "More" on its bar: it
    /// is about the one in sight, also after moving on, and from the room's files, which are
    /// known by their messages alone. Forwarded, from both; shown in the conversation; opened
    /// with another app. Deleted while it is asked where to, it goes nowhere.
    func testWhatIsLookedAtIsForwardedShownAndOpened() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "vera\(run)"
        let mine = try await lab.register(me, "vera-secret-1", signedIn: true)
        let ben = try await lab.register("bas\(run)", "bas-secret-1", signedIn: true)
        let notes = "Glaze notes \(run)", room = "Clay films \(run)"
        let notesId = try await ben.createRoom(named: notes, invite: [mine.userId])
        let roomId = try await ben.createRoom(named: room, invite: [mine.userId])
        for id in [notesId, roomId] { try await mine.join(id) }
        let tile = try await ben.sendFile(pngOf(.orange, width: 64, height: 48), named: "tile.png", mime: "image/png", as: "m.image",
                                          info: ["w": 64, "h": 48], to: roomId)
        // (Enough said since for it to be out of sight.)
        for n in 1 ... 12 { try await ben.send("a word on the glaze, \(n)", to: roomId) }
        let film = try await ben.sendFile(glazeFilm, named: "kiln.mp4", mime: "video/mp4", as: "m.video",
                                          info: ["w": 64, "h": 48, "duration": 1000], caption: ("the kiln film", "the kiln film", []), to: roomId)
        func forwarded() async throws -> [String] {
            // (In the order they were sent: the server gives the newest first.)
            try await ben.events(in: notesId).reversed().filter { $0["type"] as? String == "m.room.message" }
                .compactMap { content($0)["filename"] as? String ?? content($0)["body"] as? String }
        }
        func linked(_ words: String = "Linked message") -> XCUIElement {
            app.descendants(matching: .any).matching(NSPredicate(
                format: "identifier == 'message' AND label CONTAINS 'Linked message' AND label CONTAINS %@", words)).firstMatch
        }
        signIn(lab, me, "vera-secret-1")
        tap(app.buttons["room \(room)"], until: app.buttons["room-title"], "the conversation")
        let video = app.descendants(matching: .any)
            .matching(NSPredicate(format: "identifier == 'media' AND label CONTAINS '0:01'")).firstMatch
        let clip = element("video-alone"), picture = element("picture-alone")
        let more = element("picture-more"), forward = element("picture-forward"), show = element("picture-in-conversation")
        let there = element("forward-to \(notes)"), send = element("send-to")
        XCTAssertTrue(video.waitForExistence(timeout: 30))
        video.tap()
        XCTAssertTrue(clip.waitForExistence(timeout: 30), "the video")

        // From the conversation, after moving on to the picture.
        element("media-previous").tap()
        XCTAssertTrue(picture.waitForExistence(timeout: 30))
        try await eventually("the picture's file is here") { self.element("picture-share").isEnabled }
        more.tap()
        XCTAssertTrue(forward.waitForExistence(timeout: 10))
        XCTAssertTrue(show.exists)
        XCTAssertTrue(element("picture-open-with").isEnabled)
        shot("viewer-more")
        forward.tap()
        XCTAssertTrue(there.waitForExistence(timeout: 15))
        XCTAssertFalse(element("forward-to \(room)").exists, "not to where it is already")
        XCTAssertFalse(send.isEnabled)
        there.tap()
        shot("viewer-forward")
        element("forward-cancel").tap()
        XCTAssertTrue(there.waitForNonExistence(timeout: 10))
        let nothing = try await forwarded()
        XCTAssertEqual(nothing, [], "nothing went by choosing alone")
        XCTAssertEqual(picture.label, "tile.png, full size")
        more.tap()
        tap(forward, until: there, "where to")
        there.tap()
        write("a tile", in: "forward-words")
        send.tap()
        XCTAssertTrue(element("sent-done").waitForExistence(timeout: 15))
        try await eventually("the picture alone went there, after the words") { try await forwarded() == ["a tile", "tile.png"] }
        element("sent-done").tap()
        XCTAssertTrue(element("sent-done").waitForNonExistence(timeout: 10))

        // Its message, far above, in the conversation.
        more.tap()
        XCTAssertTrue(show.waitForExistence(timeout: 10))
        show.tap()
        // (A picture without words of its own has none here either: it is none of those that have.)
        let marked = linked()
        XCTAssertTrue(marked.waitForExistence(timeout: 30), "the picture's message is marked")
        XCTAssertFalse(marked.label.contains("a word on the glaze") || marked.label.contains("the kiln film"), marked.label)
        XCTAssertFalse(picture.exists)

        // From the room's files.
        tap(app.buttons["room-title"], until: element("files-row"), "the room's info")
        let files = app.descendants(matching: .any).matching(identifier: "room-file")
        tap(element("files-row"), until: files.firstMatch, "the files")
        let oldest = files.element(boundBy: 1)
        XCTAssertTrue(oldest.waitForExistence(timeout: 30))
        oldest.tap()
        XCTAssertTrue(picture.waitForExistence(timeout: 30))
        element("media-next").tap()
        XCTAssertTrue(clip.waitForExistence(timeout: 30))
        // (Its words corrected since the files were listed: it is the same film, and goes as it is now.)
        try await ben.recaption(film, "the kiln film, corrected", in: roomId)
        more.tap()
        tap(forward, until: there, "where to, from the files")
        there.tap()
        send.tap()
        XCTAssertTrue(element("sent-done").waitForExistence(timeout: 15))
        try await eventually("and the video after it") { try await forwarded() == ["a tile", "tile.png", "kiln.mp4"] }
        let latest = try await ben.events(in: notesId).first { $0["type"] as? String == "m.room.message" }
        XCTAssertEqual(latest.map { content($0)["body"] as? String }, "the kiln film, corrected")
        element("sent-done").tap()
        XCTAssertTrue(element("sent-done").waitForNonExistence(timeout: 10))

        // Deleted while it is asked where to.
        element("media-previous").tap()
        XCTAssertTrue(picture.waitForExistence(timeout: 30))
        more.tap()
        tap(forward, until: there, "where to, once more")
        try await ben.delete(tile, in: roomId)
        XCTAssertTrue(element("media-forward-problem").waitForExistence(timeout: 30), "nothing to forward any more")
        XCTAssertFalse(send.exists)
        element("forward-cancel").tap()
        XCTAssertTrue(element("media-forward-problem").waitForNonExistence(timeout: 10))

        // The video's message, from the files; and at last iOS's own list of apps, or that there is none.
        element("media-next").tap()
        XCTAssertTrue(clip.waitForExistence(timeout: 30))
        more.tap()
        XCTAssertTrue(show.waitForExistence(timeout: 10))
        show.tap()
        XCTAssertTrue(linked("the kiln film").waitForExistence(timeout: 30), "the video's message is marked")
        XCTAssertTrue(app.buttons["room-title"].label.contains(room))
        video.tap()
        XCTAssertTrue(clip.waitForExistence(timeout: 30))
        try await eventually("the video's file is here") { self.element("picture-share").isEnabled }
        more.tap()
        XCTAssertTrue(element("picture-open-with").waitForExistence(timeout: 10))
        element("picture-open-with").tap()
        let none = app.alerts["No app on this device opens this file."], list = app.otherElements["ActivityListView"]
        try await eventually("the apps that open it, or that there is none") { none.exists || list.exists }
        shot("viewer-open-with")
    }

    func testAPhotoGoesSmallerWithWordsAndIsShown() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "jon\(run)"
        try await lab.register(me, "jon-secret-1")
        let ivy = try await lab.register("ivy\(run)", "ivy-secret-1", signedIn: true)
        let myId = "@\(me):\(ivy.userId.split(separator: ":", maxSplits: 1)[1])"
        let room = "Kiln photos \(run)"
        let roomId = try await ivy.createRoom(named: room, invite: [myId])
        try await ivy.send("show me the kiln", to: roomId)

        signIn(lab, me, "jon-secret-1")
        expandSection("Invites")
        let accept = app.buttons["accept \(room)"]
        XCTAssertTrue(accept.waitForExistence(timeout: 60), "the invitation to \(room)")
        tap(accept, until: message("show me the kiln"), "Ivy's message")

        // From the library: our photo, the newest, first among the simulator's own.
        tap(element("attach"), until: element("attach-pictures"), "what can be attached")
        element("attach-pictures").tap()
        let photo = app.images.matching(identifier: "PXGGridLayout-Info").firstMatch
        if !photo.waitForExistence(timeout: 30) {
            add(XCTAttachment(string: app.debugDescription))
            shot("picker")
            return XCTFail("no photo in the picker")
        }
        photo.tap()
        let chosen = app.buttons["Done"]
        XCTAssertTrue(chosen.waitForExistence(timeout: 10), "the picker's Done")
        chosen.tap()
        XCTAssertTrue(element("picked").waitForExistence(timeout: 30), "the photo, ready to go")
        shot("picked")
        let composer = element("composer")
        composer.tap()
        composer.typeText("the kiln at night")
        app.buttons["send"].tap()

        // At Ivy: a picture, brought down to 2048 pixels, with a small version and the words.
        try await eventually("the photo at Ivy", seconds: 60) {
            guard let sent = try await ivy.events(in: roomId).first(where: { content($0)["msgtype"] as? String == "m.image" })
            else { return false }
            let info = content(sent)["info"] as? [String: Any] ?? [:]
            XCTAssertEqual(content(sent)["body"] as? String, "the kiln at night")
            XCTAssertEqual(info["mimetype"] as? String, "image/jpeg")
            XCTAssertEqual(info["w"] as? Int, 2048)
            XCTAssertEqual(info["h"] as? Int, 1365)
            XCTAssertNotNil(info["thumbnail_info"], "a small version")
            return true
        }

        // Here: shown, and a touch shows it whole.
        let picture = element("media")
        XCTAssertTrue(picture.waitForExistence(timeout: 30), "the photo in the conversation")
        XCTAssertTrue(message("the kiln at night").waitForExistence(timeout: 30), "its words")
        shot("sent")
        picture.tap()
        // By itself, in the app's own viewer, as on Android and the web: the whole screen, on
        // black, named by its words; the bar over it leads back to the conversation.
        let whole = element("picture-alone")
        XCTAssertTrue(whole.waitForExistence(timeout: 30), "the photo shown whole")
        XCTAssertEqual(whole.label, "the kiln at night, full size")
        shot("shown")
        let close = element("picture-close")
        XCTAssertEqual(close.label, "Back to \(room)")
        close.tap()
        XCTAssertTrue(whole.waitForNonExistence(timeout: 15), "back in the conversation")

        // Words under a picture are drawn as a message's are (they were plain words before,
        // 2026-12-02): a name in them is the pill of whom it names, read by their name alone.
        try await ivy.sendFile(
            pngOf(.orange), named: "glaze.png", mime: "image/png", as: "m.image", info: ["w": 120, "h": 80],
            caption: (words: "@\(me) look at this glaze",
                      html: "<a href=\"https://matrix.to/#/\(myId)\">\(me)</a> look at this glaze", mentioning: [myId]),
            to: roomId)
        let captioned = message("look at this glaze")
        XCTAssertTrue(captioned.waitForExistence(timeout: 30), "the picture with words under it")
        // (A pill's name is read with a space that does not break either side of it.)
        try await eventually("the name in its words as a pill") {
            captioned.label.contains(me) && !captioned.label.contains("@\(me)")
        }
        shot("caption-mention")
    }

    /// A picture by itself is turned a quarter left or right from the bar over it, as on
    /// Android and the web: on its side it is as large as fits that way. It turns only as it
    /// is shown, so that it is upright again when it is looked at anew. Its details are on the
    /// bar as well. Pictures of it on its side in light and dark (`picture-turn-…`).
    func testAPictureByItselfIsTurnedAQuarterLeftOrRight() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "una\(run)"
        try await lab.register(me, "una-secret-1")
        let vos = try await lab.register("vos\(run)", "vos-secret-1", signedIn: true)
        let room = "Tiles \(run)"
        let roomId = try await vos.createRoom(named: room, invite: ["@\(me):\(vos.server)"])
        try await vos.send("the new tile", to: roomId)
        let tile = pngOf(.orange, width: 64, height: 48)
        let tileId = try await vos.sendFile(tile, named: "tile.png", mime: "image/png", as: "m.image", info: ["w": 64, "h": 48], to: roomId)
        let tileSent = try sent(tileId, try await vos.events(in: roomId))

        signIn(lab, me, "una-secret-1")
        expandSection("Invites")
        let accept = app.buttons["accept \(room)"]
        XCTAssertTrue(accept.waitForExistence(timeout: 60), "the invitation to \(room)")
        tap(accept, until: message("the new tile"), "Vos's message")
        let picture = element("media")
        XCTAssertTrue(picture.waitForExistence(timeout: 30), "the picture in the conversation")
        let whole = element("picture-alone")
        tap(picture, until: whole, "the picture by itself")
        XCTAssertEqual(whole.label, "tile.png, full size")
        XCTAssertFalse(element("media-previous").exists || element("media-next").exists, "a lone picture has no neighbours")
        XCTAssertEqual(element("picture-close").label, "Back to \(room)")
        try await eventually("the picture, wider than high as it was sent") { wide(drawnBox()) }
        try await Task.sleep(for: .milliseconds(500))
        let upright = drawnBox()

        // A quarter right: on its side, as large as fits that way (on a device held upright,
        // as wide as it was, and a third higher than that).
        let right = element("picture-turn-right"), left = element("picture-turn-left")
        XCTAssertEqual(right.label, "Turn right")
        XCTAssertEqual(left.label, "Turn left")
        right.tap()
        try await eventually("the picture on its side, higher than wide") { high(drawnBox()) }
        try await Task.sleep(for: .milliseconds(600))
        let sideways = drawnBox()
        XCTAssertEqual(sideways.width, upright.width, accuracy: 4, "as wide on its side as upright: \(sideways), \(upright)")
        XCTAssertEqual(sideways.height, sideways.width * 4 / 3, accuracy: 6, "as large as fits on its side: \(sideways)")
        shot("picture-turn-light")
        // A quarter left brings it back upright; another, on its other side.
        left.tap()
        try await eventually("upright again") { wide(drawnBox()) }
        left.tap()
        try await eventually("on its other side") { high(drawnBox()) }

        // Its details, from the bar.
        element("picture-details").tap()
        details([
            ("sent-by", "Sent by", "vos\(run)"),
            ("sent", "Sent", tileSent),
            ("file-name", "File name", "tile.png"),
            ("type", "Type", "image/png"),
            ("size", "Size", size(tile.count)),
            ("resolution", "Resolution", "64 × 48"),
        ], of: "the picture, from the bar")
        element("details-close").tap()
        XCTAssertTrue(element("detail-sent-by").waitForNonExistence(timeout: 10), "its details, gone")
        XCTAssertTrue(element("picture-share").waitForExistence(timeout: 10), "the way to share it")

        // Only as it is shown: looked at anew, it is as it was sent.
        element("picture-close").tap()
        XCTAssertTrue(whole.waitForNonExistence(timeout: 15), "back in the conversation")
        tap(picture, until: whole, "the picture by itself again")
        try await eventually("upright, as it was sent") { wide(drawnBox()) }

        // On its side in dark: the app started again, still signed in.
        app.terminate()
        app.launchArguments = ["--mute", "-brightness", "dark"]
        app.launch()
        if !picture.waitForExistence(timeout: 30) {
            tap(app.buttons["room \(room)"], until: picture, "the conversation again, in dark")
        }
        tap(picture, until: whole, "the picture by itself, in dark")
        try await eventually("the picture, in dark") { wide(drawnBox()) }
        right.tap()
        try await eventually("on its side, in dark") { high(drawnBox()) }
        try await Task.sleep(for: .milliseconds(600))
        shot("picture-turn-dark")
    }

    /// Whether `box` is clearly wider than high, or higher than wide.
    private func wide(_ box: CGRect) -> Bool { box.width > box.height * 1.2 }
    private func high(_ box: CGRect) -> Bool { box.height > box.width * 1.2 }

    /// Where the picture by itself is drawn on the screen, in points: the box around what is
    /// not black between the bar over it and the foot of the screen (the last 40 points, where
    /// the home indicator stands white on black, are left out).
    private func drawnBox() -> CGRect {
        let top = element("picture-bar").frame.maxY
        let screenshot = XCUIScreen.main.screenshot().image
        guard let image = screenshot.cgImage else { return .zero }
        // A quarter of its pixels each way: enough to find its edges within a few points.
        let (wide, high) = (image.width / 4, image.height / 4)
        var pixels = [UInt8](repeating: 0, count: wide * high * 4)
        guard let context = CGContext(data: &pixels, width: wide, height: high, bitsPerComponent: 8, bytesPerRow: wide * 4,
                                      space: CGColorSpace(name: CGColorSpace.sRGB)!,
                                      bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else { return .zero }
        context.draw(image, in: CGRect(x: 0, y: 0, width: wide, height: high))
        let points = screenshot.size.width / CGFloat(wide)
        let first = Int((top / points).rounded(.up)) + 1
        let last = high - Int((40 / points).rounded(.up))
        var (left, right, upper, lower) = (Int.max, -1, Int.max, -1)
        for y in first..<max(first, last) {
            for x in 0..<wide {
                let at = (y * wide + x) * 4
                if Int(pixels[at]) + Int(pixels[at + 1]) + Int(pixels[at + 2]) > 150 {
                    left = min(left, x)
                    right = max(right, x)
                    upper = min(upper, y)
                    lower = max(lower, y)
                }
            }
        }
        guard right >= 0 else { return .zero }
        return CGRect(x: CGFloat(left) * points, y: CGFloat(upper) * points,
                      width: CGFloat(right - left + 1) * points, height: CGFloat(lower - upper + 1) * points)
    }

    /// A picture and a video someone sent each tell their details, from "Details" among what
    /// can be done with the message (they are on the bar over it by itself as well): who sent it and when, its file name, kind, size, width and
    /// height; the video also its length and how its picture and sound are coded, as
    /// AVFoundation reads its file. In the words and order of Android's, from the "i" on its
    /// viewer's bar (FilesTest). Pictures of the video's in light, dark and black
    /// (`details-…`).
    func testAPictureAndAVideoTellTheirDetails() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "noa\(run)"
        try await lab.register(me, "noa-secret-1")
        let kai = try await lab.register("kai\(run)", "kai-secret-1", signedIn: true)
        let room = "Glazes \(run)"
        let roomId = try await kai.createRoom(named: room, invite: ["@\(me):\(kai.server)"])
        try await kai.send("the new celadon", to: roomId)
        let still = pngOf(UIColor(red: 0.62, green: 0.76, blue: 0.66, alpha: 1), width: 64, height: 48)
        let pictureId = try await kai.sendFile(still, named: "celadon.png", mime: "image/png", as: "m.image",
                                               info: ["w": 64, "h": 48], to: roomId)
        let videoId = try await kai.sendFile(glazeFilm, named: "glaze.mp4", mime: "video/mp4", as: "m.video",
                                             info: ["w": 64, "h": 48, "duration": 1000], to: roomId)
        let events = try await kai.events(in: roomId, with: [pictureId, videoId])
        let pictureSent = try sent(pictureId, events), videoSent = try sent(videoId, events)

        signIn(lab, me, "noa-secret-1")
        expandSection("Invites")
        let accept = app.buttons["accept \(room)"]
        XCTAssertTrue(accept.waitForExistence(timeout: 60), "the invitation to \(room)")
        tap(accept, until: message("the new celadon"), "Kai's message")
        // (The video says its length; the picture does not.)
        let picture = app.descendants(matching: .any)
            .matching(NSPredicate(format: "identifier == 'media' AND NOT (label CONTAINS '0:01')")).firstMatch
        let video = app.descendants(matching: .any)
            .matching(NSPredicate(format: "identifier == 'media' AND label CONTAINS '0:01'")).firstMatch
        XCTAssertTrue(video.waitForExistence(timeout: 60), "the video in the conversation")
        XCTAssertTrue(picture.waitForExistence(timeout: 30), "the picture in the conversation")

        // The picture's: a long press, then Details, last of what leaves it as it is.
        press(picture, until: element("action-details"), "what can be done with the picture")
        shot("details-actions")
        element("action-details").tap()
        details([
            ("sent-by", "Sent by", "kai\(run)"),
            ("sent", "Sent", pictureSent),
            ("file-name", "File name", "celadon.png"),
            ("type", "Type", "image/png"),
            ("size", "Size", size(still.count)),
            ("resolution", "Resolution", "64 × 48"),
        ], of: "the picture")
        shot("details-picture")
        element("details-close").tap()
        XCTAssertTrue(element("detail-sent-by").waitForNonExistence(timeout: 10), "the picture's details, gone")

        // The video's: its length too, and how it is coded, once its file is read.
        let videoLines: [Line] = [
            ("sent-by", "Sent by", "kai\(run)"),
            ("sent", "Sent", videoSent),
            ("file-name", "File name", "glaze.mp4"),
            ("type", "Type", "video/mp4"),
            ("size", "Size", size(glazeFilm.count)),
            ("resolution", "Resolution", "64 × 48"),
            ("length", "Length", "0:01"),
            ("video-coding", "Video coding", "H.264 (video/avc), 10 frames a second"),
            ("sound-coding", "Sound coding", "AAC (audio/mp4a-latm), mono, 48.0 kHz"),
        ]
        press(video, until: element("action-details"), "what can be done with the video")
        element("action-details").tap()
        XCTAssertTrue(element("detail-sound-coding").waitForExistence(timeout: 60), "how the video's sound is coded")
        details(videoLines, of: "the video")
        settle()
        shot("details-light")
        element("details-close").tap()
        XCTAssertTrue(element("detail-sent-by").waitForNonExistence(timeout: 10), "the video's details, gone")

        // The same in dark and in black: the app started again in each, still signed in.
        for look in ["dark", "black"] {
            app.terminate()
            app.launchArguments = ["--mute", "-brightness", look]
            app.launch()
            // (It opens again the conversation that was open; else it is opened from the list.)
            if !video.waitForExistence(timeout: 30) {
                tap(app.buttons["room \(room)"], until: video, "the conversation again, in \(look)")
            }
            press(video, until: element("action-details"), "what can be done with the video, in \(look)")
            element("action-details").tap()
            XCTAssertTrue(element("detail-sound-coding").waitForExistence(timeout: 60), "the video's details, in \(look)")
            details(videoLines, of: "the video, in \(look)")
            settle()
            shot("details-\(look)")
            element("details-close").tap()
            XCTAssertTrue(element("detail-sent-by").waitForNonExistence(timeout: 10), "the video's details gone, in \(look)")
        }
    }

    /// The same details from the room's files, on the page behind its info: a long press on a
    /// picture or a video there offers them, as what can be done with its message does. A picture of the
    /// video's (`details-files`) and of what the press offers (`details-files-menu`).
    func testAPictureAndAVideoTellTheirDetailsFromTheRoomsFiles() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "ivo\(run)"
        try await lab.register(me, "ivo-secret-1")
        let kai = try await lab.register("kai\(run)", "kai-secret-1", signedIn: true)
        let room = "Kiln files \(run)"
        let roomId = try await kai.createRoom(named: room, invite: ["@\(me):\(kai.server)"])
        try await kai.send("the firing, in pictures", to: roomId)
        let still = pngOf(UIColor(red: 0.62, green: 0.76, blue: 0.66, alpha: 1), width: 64, height: 48)
        let pictureId = try await kai.sendFile(still, named: "celadon.png", mime: "image/png", as: "m.image",
                                               info: ["w": 64, "h": 48], to: roomId)
        let videoId = try await kai.sendFile(glazeFilm, named: "glaze.mp4", mime: "video/mp4", as: "m.video",
                                             info: ["w": 64, "h": 48, "duration": 1000], to: roomId)
        try await kai.send("that is all", to: roomId)
        let events = try await kai.events(in: roomId, with: [pictureId, videoId])
        let pictureSent = try sent(pictureId, events), videoSent = try sent(videoId, events)

        signIn(lab, me, "ivo-secret-1")
        expandSection("Invites")
        let accept = app.buttons["accept \(room)"]
        XCTAssertTrue(accept.waitForExistence(timeout: 60), "the invitation to \(room)")
        tap(accept, until: message("that is all"), "Kai's messages")
        let info = app.buttons["room-title"]
        XCTAssertTrue(info.waitForExistence(timeout: 30), "the bar over the conversation")
        tap(info, until: element("files-row"), "the room's info")
        // The latest first: the video, then the picture.
        let files = app.descendants(matching: .any).matching(identifier: "room-file")
        tap(element("files-row"), until: files.firstMatch, "the room's files")
        XCTAssertTrue(files.element(boundBy: 1).waitForExistence(timeout: 30), "both files")
        let video = files.element(boundBy: 0), picture = files.element(boundBy: 1)
        XCTAssertTrue(video.label.contains("glaze.mp4"), "the video first: \(video.label)")
        XCTAssertTrue(picture.label.contains("celadon.png"), "the picture after it: \(picture.label)")

        // The picture's: a long press on it, then Details.
        press(picture, until: element("file-details"), "what can be done with the picture among the files")
        XCTAssertEqual(element("file-details").label, "Details")
        shot("details-files-menu")
        element("file-details").tap()
        details([
            ("sent-by", "Sent by", "kai\(run)"),
            ("sent", "Sent", pictureSent),
            ("file-name", "File name", "celadon.png"),
            ("type", "Type", "image/png"),
            ("size", "Size", size(still.count)),
            ("resolution", "Resolution", "64 × 48"),
        ], of: "the picture, from the files")
        element("details-close").tap()
        XCTAssertTrue(element("detail-sent-by").waitForNonExistence(timeout: 10), "the picture's details, gone")

        // The video's: its length too, and how it is coded, once its file is read.
        press(video, until: element("file-details"), "what can be done with the video among the files")
        element("file-details").tap()
        XCTAssertTrue(element("detail-sound-coding").waitForExistence(timeout: 60), "how the video's sound is coded")
        details([
            ("sent-by", "Sent by", "kai\(run)"),
            ("sent", "Sent", videoSent),
            ("file-name", "File name", "glaze.mp4"),
            ("type", "Type", "video/mp4"),
            ("size", "Size", size(glazeFilm.count)),
            ("resolution", "Resolution", "64 × 48"),
            ("length", "Length", "0:01"),
            ("video-coding", "Video coding", "H.264 (video/avc), 10 frames a second"),
            ("sound-coding", "Sound coding", "AAC (audio/mp4a-latm), mono, 48.0 kHz"),
        ], of: "the video, from the files")
        settle()
        shot("details-files")
        element("details-close").tap()
        XCTAssertTrue(element("detail-sent-by").waitForNonExistence(timeout: 10), "the video's details, gone")
        XCTAssertTrue(files.firstMatch.exists, "the room's files again")
    }

    /// When a message among `events` was sent, as the server has it, in the words the app has
    /// for a time in full (as an earlier version's).
    private func sent(_ eventId: String, _ events: [[String: Any]]) throws -> String {
        let stamp = try XCTUnwrap(events.first { $0["event_id"] as? String == eventId }?["origin_server_ts"] as? NSNumber,
                                  "when \(eventId) was sent")
        return Date(timeIntervalSince1970: stamp.doubleValue / 1000)
            .formatted(Date.FormatStyle(date: .abbreviated, time: .shortened).locale(Locale(identifier: "en")))
    }

    /// A file's size as the app writes it.
    private func size(_ bytes: Int) -> String { bytes < 1000 ? "\(bytes) B" : "\((bytes + 500) / 1000) kB" }

    /// One line of the details: its name to the tests ("detail-ID"), what it is, its value.
    private typealias Line = (id: String, what: String, value: String)

    /// That the details on screen are `lines` and no others: each one thing to VoiceOver,
    /// what it is (its label) and then its value.
    private func details(_ lines: [Line], of what: String, file: StaticString = #filePath, line: UInt = #line) {
        for detail in lines {
            let row = element("detail-\(detail.id)")
            XCTAssertTrue(row.waitForExistence(timeout: 30), "\(what): \(detail.what)", file: file, line: line)
            XCTAssertEqual(row.label, detail.what, "\(what): what \(detail.id) is", file: file, line: line)
            XCTAssertEqual(row.value as? String, detail.value, "\(what): \(detail.what)", file: file, line: line)
        }
        XCTAssertFalse(element("details-reading").exists, "\(what): nothing still being read", file: file, line: line)
        let shown = app.descendants(matching: .any).matching(NSPredicate(format: "identifier BEGINSWITH 'detail-'"))
        XCTAssertEqual(Set(shown.allElementsBoundByIndex.map(\.identifier)), Set(lines.map { "detail-\($0.id)" }),
                       "\(what): those lines and no others", file: file, line: line)
    }
}

private func content(_ event: [String: Any]) -> [String: Any] { event["content"] as? [String: Any] ?? [:] }

/// A video of a second, 64 by 48 pixels, in one colour: its picture coded in H.264 at ten
/// frames a second, its sound (a tone) in AAC, in one channel at 48 kHz, in an MP4 file
/// (made with ffmpeg: libx264, baseline; aac, 8 kb/s). Android's tests send one without
/// sound (second.mp4).
private let glazeFilm = Data(base64Encoded: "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")!
