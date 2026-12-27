import XCTest

/// The files of a room, on a page behind its info: what was sent into it, latest first, each
/// shown by itself at a touch; also in an encrypted room, where the device looks through
/// what it holds. By the month they were sent in, all in a list or the pictures and videos
/// alone as squares.
final class RoomFilesTests: RoomTest {
    func testTheFilesOfARoomLatestFirstAlsoInAnEncryptedRoom() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "kay\(run)"
        try await lab.register(me, "kay-secret-1")
        let lou = try await lab.register("lou\(run)", "lou-secret-1", signedIn: true)
        let myId = "@\(me):\(lou.server)"
        let room = "Glaze notes \(run)"
        let roomId = try await lou.createRoom(named: room, invite: [myId])
        try await lou.send("the recipes follow", to: roomId)

        signIn(lab, me, "kay-secret-1")
        accept(room, saying: "the recipes follow")

        // Nothing sent yet: said so.
        touch(app.buttons["room-title"], until: element("files-row"), "the room's info")
        touch(element("files-row"), until: element("files-none"), "the room's files, none yet")
        XCTAssertEqual(element("files-none").label, "Nothing has been shared here yet.")
        let which = app.segmentedControls["files-which"]
        let all = which.buttons["All"], seen = which.buttons["Pictures and videos"]
        XCTAssertTrue(all.isSelected)
        back()

        // Lou sends a picture, and then a file.
        let imageId = try await lou.sendFile(pngOf(.orange), named: "celadon.png", mime: "image/png", as: "m.image", to: roomId)
        try await lou.sendFile(Data("3 parts feldspar, 1 part ash".utf8), named: "recipe.txt", mime: "text/plain", as: "m.file", to: roomId)
        try await lou.send("that is all", to: roomId)
        let sent = try await lou.events(in: roomId).first { $0["event_id"] as? String == imageId }
        let stamp = try XCTUnwrap(sent?["origin_server_ts"] as? NSNumber).doubleValue / 1000
        let month = Date(timeIntervalSince1970: stamp).formatted(Date.FormatStyle().month(.wide).year().locale(Locale(identifier: "en")))
        back()
        XCTAssertTrue(message("that is all").waitForExistence(timeout: 30), "word that they came")

        // The files, the latest first: what each is, how large, and who sent it.
        touch(app.buttons["room-title"], until: element("files-row"), "the room's info again")
        let files = app.descendants(matching: .any).matching(identifier: "room-file")
        touch(element("files-row"), until: files.firstMatch, "the room's files")
        let listed = files.allElementsBoundByIndex.map(\.label)
        XCTAssertEqual(listed.count, 2, "two files: \(listed)")
        XCTAssertTrue(listed[0].contains("recipe.txt") && listed[0].contains("File") && listed[0].contains("lou\(run)"),
                      "the file first, as the latest: \(listed)")
        XCTAssertTrue(listed[1].contains("celadon.png") && listed[1].contains("Picture"), "the picture after it: \(listed)")
        let heading = element("files-month")
        XCTAssertEqual(heading.label, month, "the month over them")
        XCTAssertLessThan(heading.frame.maxY, files.firstMatch.frame.minY + 1)
        shot("files")

        // The picture alone, as a square under the same month; from there by itself, and back.
        let whole = element("picture-alone")
        let squares = app.buttons.matching(identifier: "file-square")
        touch(seen, until: squares.firstMatch, "the pictures and videos")
        XCTAssertEqual(squares.count, 1)
        XCTAssertTrue(squares.firstMatch.label.contains("celadon.png"))
        XCTAssertEqual(squares.firstMatch.frame.width, squares.firstMatch.frame.height, accuracy: 1)
        XCTAssertFalse(files.firstMatch.exists, "no file that is neither")
        XCTAssertEqual(heading.label, month, "the month over it")
        settle()
        shot("files-squares")
        touch(squares.firstMatch, until: whole, "the picture from its square")
        XCTAssertEqual(whole.label, "celadon.png, full size")
        element("picture-close").tap()
        XCTAssertTrue(whole.waitForNonExistence(timeout: 15), "the squares again")
        XCTAssertTrue(seen.isSelected)
        touch(all, until: files.element(boundBy: 1), "both files again")
        XCTAssertEqual(files.allElementsBoundByIndex.map(\.label), listed)

        // A touch shows the picture by itself, in the app's own viewer, as from its message;
        // back leads to the files again.
        files.element(boundBy: 1).tap()
        XCTAssertTrue(whole.waitForExistence(timeout: 30), "the picture by itself")
        XCTAssertEqual(whole.label, "celadon.png, full size")
        try await Task.sleep(for: .seconds(2))
        shot("file-shown")
        XCTAssertEqual(element("picture-close").label, "Back to \(room)")
        element("picture-close").tap()
        XCTAssertTrue(whole.waitForNonExistence(timeout: 15), "the files again")
        back()
        back()
        back()

        // A room of the user's own, encrypted: a photo sent into it is among its files too.
        let own = "Secret glazes \(run)"
        touch(app.buttons["start"], until: element("start-room"), "what can be started")
        element("start-room").tap()
        write(own, in: "room-name")
        element("create-room").tap()
        XCTAssertTrue(element("composer").waitForExistence(timeout: 60), "the new room")
        touch(element("attach"), until: element("attach-pictures"), "what can be attached")
        element("attach-pictures").tap()
        let photo = app.images.matching(identifier: "PXGGridLayout-Info").firstMatch
        XCTAssertTrue(photo.waitForExistence(timeout: 30), "a photo in the picker")
        photo.tap()
        app.buttons["Done"].tap()
        XCTAssertTrue(element("picked").waitForExistence(timeout: 30), "the photo, ready to go")
        app.buttons["send"].tap()
        XCTAssertTrue(element("media").waitForExistence(timeout: 60), "the photo in the conversation")
        // (Sent, not still on its way: the files are what the room holds.)
        try await Task.sleep(for: .seconds(5))
        touch(app.buttons["room-title"], until: element("files-row"), "the new room's info")
        XCTAssertTrue(showing("End-to-end encrypted").exists, "an encrypted room")
        touch(element("files-row"), until: files.firstMatch, "the photo among the room's files", timeout: 60)
        XCTAssertTrue(files.firstMatch.label.contains("Picture"), "a picture: \(files.firstMatch.label)")
        shot("files-encrypted")
    }
}
