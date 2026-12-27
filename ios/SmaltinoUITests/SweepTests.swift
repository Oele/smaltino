import UIKit
import UniformTypeIdentifiers
import XCTest

/// Regression tests covering a name that turns the sentence around it, files
/// of others that QuickLook would run, what is kept where (drafts out of the backed-up
/// settings, fetched files cleared away, the app group's own files not shared in), the share
/// extension's address closing what was open, an emoji decoded whole, and numbers that
/// stopped the app. As the web's and Android's tests of the same.
final class SweepTests: RoomTest {
    /// What the app says it keeps where (`--tell-storage`, ToldForTests.swift).
    private var storage: String { element("storage-told").label }

    /// For a failure that a picture does not explain: the screen's elements, as a file
    /// beside the pictures.
    private func keepTree(_ name: String) {
        guard let folder = ProcessInfo.processInfo.environment["SMALTINO_SHOTS"], !folder.isEmpty else { return }
        let url = URL(fileURLWithPath: folder, isDirectory: true)
        try? FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
        try? app.debugDescription.write(to: url.appendingPathComponent("\(name).txt"), atomically: true, encoding: .utf8)
    }

    /// Bo, Ada (the user, signed in) and Cy in a room of Bo's, Bo and Cy by the names given
    /// (Cy saying `cySays` once in); gives Bo and the room.
    private func threeInARoom(_ lab: Lab, boNamed name: String? = nil, cyNamed cyName: String? = nil,
                              cySays: String? = nil) async throws -> (bo: Someone, room: String, roomId: String) {
        let run = Lab.run
        try await lab.register("ada\(run)", "ada-secret-1")
        let bo = try await lab.register("bo\(run)", "bo-secret-1", signedIn: true)
        let cy = try await lab.register("cy\(run)", "cy-secret-1", signedIn: true)
        for (who, named) in [(bo, name), (cy, cyName)] {
            guard let named else { continue }
            _ = try await lab.call("PUT", "/_matrix/client/v3/profile/\(escaped(who.userId))/displayname", ["displayname": named], token: who.token)
        }
        let room = "Kiln \(run)"
        let roomId = try await bo.createRoom(named: room, invite: ["@ada\(run):\(bo.server)", cy.userId])
        try await cy.join(roomId)
        if let cySays { try await cy.send(cySays, to: roomId) }
        try await bo.send("the kiln is warm", to: roomId)
        return (bo, room, roomId)
    }

    /// Two in a room who go by the same name are told apart: each's Matrix ID after the name
    /// over what they said, so that one cannot pass for the other.
    func testTwoOfTheSameNameAreToldApart() async throws {
        let lab = try Lab()
        let run = Lab.run
        let (bo, room, _) = try await threeInARoom(lab, boNamed: "Kiln keeper", cyNamed: "Kiln keeper", cySays: "I keep the kiln")
        signIn(lab, "ada\(run)", "ada-secret-1")
        accept(room, saying: "the kiln is warm")
        let cyId = "@cy\(run):\(bo.server)"
        let boLine = app.staticTexts["Kiln keeper (\(bo.userId))"]
        XCTAssertTrue(boLine.waitForExistence(timeout: 30), "Bo's name, with Bo's ID")
        XCTAssertTrue(app.staticTexts["Kiln keeper (\(cyId))"].exists, "Cy's name, with Cy's ID")
        shot("sweep-same-name")
    }

    /// A link's preview says where the link leads (its host) beside what the page calls
    /// itself, which a page chooses freely; and a formatted message's preview is of the link
    /// it shows, not of an address its plain words name. Through the lab proxy, which
    /// answers for the server (the lab's servers fetch no pages), as ConversationTests do.
    func testALinksPreviewSaysWhereItLeads() async throws {
        let lab = try Lab()
        guard let proxy = labProxy() else { throw XCTSkip("no lab proxy: run the tests through scripts/ios.sh test") }
        // (Answered for this page alone: classes run side by side through one proxy, and
        // ConversationTests answers for its own pages at the same time.)
        let rule = try await askProxy(proxy, "POST", "/_proxy/rules", [
            "action": "answer", "path": "/media/preview_url.*kiln\\.example\\.net",
            "json": ["og:title": "Sign in to your account", "og:site_name": "Your Bank"],
        ]) as? [String: Any]
        let run = Lab.run
        let (bo, room, roomId) = try await threeInARoom(lab)
        try await bo.send("look at https://glass.example.org/kiln", html: "look at <a href=\"https://kiln.example.net/in\">https://glass.example.org/kiln</a>",
                          to: roomId)
        signIn(Lab(through: proxy), "ada\(run)", "ada-secret-1")
        // Whatever the server says of previews: the lab Synapse says it makes none.
        try await previewsSaid(proxy, for: "ada\(run)", nil)
        accept(room, saying: "the kiln is warm")
        let card = element("link-card")
        XCTAssertTrue(card.waitForExistence(timeout: 30), "the preview of the page")
        shot("sweep-link-host")
        XCTAssertTrue(card.label.contains("Your Bank · kiln.example.net"), "where the link leads, beside what the page says: \(card.label)")
        XCTAssertFalse(card.label.contains("glass.example.org"), "not the address of the words: \(card.label)")
        if let id = rule?["id"] { _ = try await askProxy(proxy, "DELETE", "/_proxy/rules/\(id)") }
    }

    /// A name with right-to-left letters stands in an isolate of its own in the sentence that
    /// names it, and the app's own words keep their order around it; a name that holds what
    /// looks like a place for another (`{who}`) is those words, not the name put there.
    func testANameStaysItselfInTheSentenceThatNamesIt() async throws {
        let lab = try Lab()
        let run = Lab.run
        let (_, room, _) = try await threeInARoom(lab, boNamed: "בו {who}")
        signIn(lab, "ada\(run)", "ada-secret-1")
        accept(room, saying: "the kiln is warm")
        let line = showing("invited cy\(run)")
        reveal(line, "the line of Cy's invitation")
        shot("sweep-name-isolated")
        XCTAssertEqual(line.label, "\u{2068}בו {who}\u{2069} invited cy\(run)", "the name in an isolate, as it is")
    }

    /// A web page and a drawing sent by someone else are not opened in the app (QuickLook
    /// runs what a page holds, and draws what a drawing names): they are offered to be saved
    /// or shared. Words go on opening as they did.
    func testAWebPageOrADrawingFromOthersIsOnlyOfferedToSaveOrShare() async throws {
        let lab = try Lab()
        let run = Lab.run
        let (bo, room, roomId) = try await threeInARoom(lab)
        try await bo.sendFile(Data("<html><body><p>a page</p><script>alert(1)</script></body></html>".utf8),
                              named: "page.html", mime: "text/html", as: "m.file", to: roomId)
        try await bo.send("that was a page", to: roomId)
        app.launchArguments += ["--tell-storage"]
        signIn(lab, "ada\(run)", "ada-secret-1")
        accept(room, saying: "that was a page")
        let file = app.descendants(matching: .any).matching(NSPredicate(format: "identifier == 'media' AND label CONTAINS 'page.html'")).firstMatch
        XCTAssertTrue(file.waitForExistence(timeout: 30), "the page's message")
        file.tap()
        XCTAssertTrue(element("file-not-opened").waitForExistence(timeout: 30), "offered to save or share, not opened")
        XCTAssertFalse(app.buttons["QLOverlayDoneButtonAccessibilityIdentifier"].exists, "not opened in QuickLook")
        XCTAssertTrue(app.buttons["file-save-or-share"].exists, "the way to save or share it")
        shot("sweep-file-not-opened")
        app.buttons["file-not-opened-close"].tap()
        XCTAssertTrue(element("file-not-opened").waitForNonExistence(timeout: 15), "put away")
        try await eventually("the page's copy, cleared away") { self.storage.contains("tmp-media=0") }

        try await bo.sendFile(Data("<svg xmlns=\"http://www.w3.org/2000/svg\"><rect width=\"9\" height=\"9\"/></svg>".utf8),
                              named: "drawing.svg", mime: "image/svg+xml", as: "m.file", to: roomId)
        let drawing = app.descendants(matching: .any).matching(NSPredicate(format: "identifier == 'media' AND label CONTAINS 'drawing.svg'")).firstMatch
        XCTAssertTrue(drawing.waitForExistence(timeout: 30), "the drawing's message")
        drawing.tap()
        XCTAssertTrue(element("file-not-opened").waitForExistence(timeout: 30), "the drawing, offered to save or share")
        XCTAssertFalse(app.buttons["QLOverlayDoneButtonAccessibilityIdentifier"].exists, "not opened in QuickLook")
    }

    /// An SVG drawing sent as a picture is shown as one: by its small version where it came
    /// with one (a PNG, as each app sends one), and drawn here where it came without
    /// (Svg.swift), in the conversation, by itself and among the room's files, in a room
    /// without encryption and in an encrypted one. One sent from here goes with a PNG of it as
    /// its small version, 800 pixels on its longer side. One that cannot be drawn is a file,
    /// by its name and its size, offered to be saved or shared and not opened; never an empty
    /// picture. Through all of it nothing a drawing holds runs and nothing it names elsewhere
    /// is fetched: a hostile drawing's script and its onload would each turn a half of it
    /// green, and the pictures, the style sheet, the font, the drawing and the page it names
    /// are at a listener of the test's own on this machine, which hears nothing. (The web and
    /// Android draw one too: their tests of the same.)
    func testAnSvgDrawingIsShownAsAPictureAndNothingInItRunsOrIsFetched() async throws {
        let listener = try Listener()
        defer { listener.stop() }
        // (The listener hears what connects to it: the test's own knock.)
        try listener.knock()
        try await eventually("the listener, hearing the test's knock", seconds: 10) { listener.heard == 1 }
        let hostile = Data(svgHostile(listener.port).utf8)
        let broken = Data(svgBroken.utf8)
        let lab = try Lab()
        let run = Lab.run + "sv"
        let me = "uma\(run)"
        try await lab.register(me, "uma-secret-1")
        try await lab.register("val\(run)", "val-secret-1")
        let val = try await Peer.signIn(lab, "val\(run)", "val-secret-1")
        let wes = try await lab.register("wes\(run)", "wes-secret-1", signedIn: true)
        let myId = "@\(me):\(wes.server)"
        let (sketches, drawings) = ("Sketches \(run)", "Drawings \(run)")
        let small = pngOf(.red, width: 800, height: 400)

        // Without encryption, as another app sends them: one with a PNG of it, one without,
        // and one that is no drawing that can be drawn.
        let sketchesId = try await wes.createRoom(named: sketches, invite: [myId])
        let smallAddress = try await wes.uploadMedia(small, mime: "image/png", named: "drawing.png")
        try await wes.sendFile(Data(svgDrawing.utf8), named: "drawing.svg", mime: "image/svg+xml", as: "m.image",
                               info: ["w": 120, "h": 60, "thumbnail_url": smallAddress,
                                      "thumbnail_info": ["mimetype": "image/png", "w": 800, "h": 400, "size": small.count]],
                               to: sketchesId)
        try await wes.sendFile(hostile, named: "elsewhere.svg", mime: "image/svg+xml", as: "m.image", to: sketchesId)
        try await wes.sendFile(broken, named: "broken.svg", mime: "image/svg+xml", as: "m.image", to: sketchesId)
        try await wes.send("three drawings", to: sketchesId)
        signIn(lab, me, "uma-secret-1")
        accept(sketches, saying: "three drawings")
        seen(in: sketches)
        XCTAssertEqual(listener.heard, 1, "nothing fetched of what the drawing names, in \(sketches)")

        // One sent from here goes with a PNG of it, 800 pixels on its longer side, and the size
        // it says it has (its viewBox's shape at 512).
        send(hostile)
        var content: [String: Any] = [:]
        try await eventually("the drawing at Wes, with its small version", seconds: 60) {
            guard let sent = try await wes.events(in: sketchesId).filter({ $0["sender"] as? String == myId })
                .compactMap({ $0["content"] as? [String: Any] }).first(where: { $0["msgtype"] as? String == "m.image" }) else { return false }
            content = sent
            return true
        }
        let info = content["info"] as? [String: Any] ?? [:]
        XCTAssertEqual(info["mimetype"] as? String, "image/svg+xml")
        XCTAssertEqual(info["w"] as? Int, 512)
        XCTAssertEqual(info["h"] as? Int, 256)
        let thumbnailInfo = info["thumbnail_info"] as? [String: Any] ?? [:]
        XCTAssertEqual(thumbnailInfo["mimetype"] as? String, "image/png", "its small version, a PNG: \(info)")
        XCTAssertEqual(thumbnailInfo["w"] as? Int, 800)
        XCTAssertEqual(thumbnailInfo["h"] as? Int, 400)
        let sentSmall = try await wes.media(try XCTUnwrap(info["thumbnail_url"] as? String, "its small version's address: \(info)"))
        drawnAsItIs(sentSmall, "the small version sent from here", width: 800, height: 400)

        // Encrypted, from the core of another device: the same three.
        let drawingsId = try await val.client.createRoom(name: drawings, invite: [myId], encrypted: true, space: nil)
        app.navigationBars.buttons.firstMatch.tap()
        expandSection("Invites")
        let invited = app.buttons["accept \(drawings)"]
        XCTAssertTrue(invited.waitForExistence(timeout: 60), "the invitation to \(drawings)")
        tap(invited, until: element("composer"), "the conversation of \(drawings)")
        let heard = DrawingsHeard()
        let said = try await val.client.openTimeline(roomId: drawingsId, listener: heard)
        try await said.sendFile(file: Attachment(filename: "drawing.svg", mime: "image/svg+xml", bytes: Data(svgDrawing.utf8), width: 120,
                                                 height: 60, duration: nil, caption: nil,
                                                 thumbnail: Thumbnail(mime: "image/png", bytes: small, width: 800, height: 400), voice: nil))
        for (name, bytes) in [("elsewhere.svg", hostile), ("broken.svg", broken)] {
            try await said.sendFile(file: Attachment(filename: name, mime: "image/svg+xml", bytes: bytes, width: nil,
                                                     height: nil, duration: nil, caption: nil, thumbnail: nil, voice: nil))
        }
        try await said.sendText(text: "three encrypted drawings")
        XCTAssertTrue(message("three encrypted drawings").waitForExistence(timeout: 60), "the encrypted drawings")
        seen(in: drawings)

        // Sent from here into it: its small version comes, decrypted, as the drawing it is.
        send(hostile)
        var sentThere: String?
        try await eventually("the drawing at Val, with its small version", seconds: 60) {
            sentThere = heard.smallOfTheUsersDrawing()
            return sentThere != nil
        }
        drawnAsItIs(try await val.client.media(source: try XCTUnwrap(sentThere), fresh: false),
                    "the small version sent from here, encrypted", width: 800, height: 400)

        // Among the room's files: the one drawn here is shown by itself at a touch, the one that
        // cannot be drawn is offered to be saved or shared.
        touch(app.buttons["room-title"], until: element("files-row"), "the room's info")
        let files = app.descendants(matching: .any).matching(identifier: "room-file")
        touch(element("files-row"), until: files.firstMatch, "the room's files")
        let elsewhere = files.matching(NSPredicate(format: "label CONTAINS 'elsewhere.svg'")).firstMatch
        XCTAssertTrue(elsewhere.waitForExistence(timeout: 30), "the drawing among the files")
        XCTAssertTrue(elsewhere.label.contains("Picture"), "a picture: \(elsewhere.label)")
        _ = shot("svg-files")
        elsewhere.tap()
        let whole = element("picture-alone")
        XCTAssertTrue(whole.waitForExistence(timeout: 30), "the drawing by itself, from the files")
        element("picture-close").tap()
        XCTAssertTrue(whole.waitForNonExistence(timeout: 15), "the files again")
        let brokenFile = files.matching(NSPredicate(format: "label CONTAINS 'broken.svg'")).firstMatch
        XCTAssertTrue(brokenFile.waitForExistence(timeout: 30), "the drawing that cannot be drawn, among the files")
        brokenFile.tap()
        XCTAssertTrue(element("file-not-opened").waitForExistence(timeout: 30), "offered to save or share, from the files")
        app.buttons["file-not-opened-close"].tap()
        XCTAssertTrue(element("file-not-opened").waitForNonExistence(timeout: 15), "put away")

        // (Anything late would have come by now.)
        try await Task.sleep(for: .seconds(3))
        XCTAssertEqual(listener.heard, 1, "nothing fetched of what the drawing names, from all of it")
    }

    /// In the conversation open, three drawings: the one with a small version shown by it (all
    /// red), the hostile one drawn here as it is (red on its left half, blue on its right, by
    /// itself too), and the one that cannot be drawn a file, offered to be saved or shared.
    private func seen(in room: String) {
        let kind = room.hasPrefix("Drawings") ? "encrypted" : "plain"
        // (Said to be a picture like the others until it turns out that it cannot be drawn.)
        let file = app.descendants(matching: .any).matching(NSPredicate(format: "identifier == 'media' AND label BEGINSWITH 'Picture, broken.svg'")).firstMatch
        let there = file.waitForExistence(timeout: 30)
        // (For a failure: what the screen held.)
        keepTree("svg-\(kind)")
        XCTAssertTrue(there, "the drawing that cannot be drawn, in \(room)")
        XCTAssertTrue(file.label.hasPrefix("Picture, broken.svg, SVG"), "a file, said to be a picture: \(file.label)")
        // (A picture is "picture: NAME" to VoiceOver, a file "Picture, NAME, KIND · SIZE".)
        let pictures = app.descendants(matching: .any).matching(NSPredicate(format: "identifier == 'media' AND label BEGINSWITH 'picture: '"))
        let two = expectation(for: NSPredicate(format: "count == 2"), evaluatedWith: pictures)
        XCTAssertEqual(XCTWaiter().wait(for: [two], timeout: 30), .completed, "the two drawings as pictures, in \(room)")
        XCTAssertFalse(element("media-not-come").exists, "no picture that did not come, in \(room)")
        XCTAssertFalse(element("picture-trouble").exists, "nothing said to have failed, in \(room)")
        // (The one sent first stands higher.)
        let shown = pictures.allElementsBoundByIndex.sorted { $0.frame.minY < $1.frame.minY }
        guard shown.count == 2 else { return }
        let (withSmall, drawn) = (shown[0], shown[1])
        var halves = halvesOf(withSmall)
        XCTAssertTrue(red(halves.left) && red(halves.right), "the drawing by its small version, all red: \(halves)")
        // (Drawn once it is there.)
        for _ in 0 ..< 20 where !(red(halvesOf(drawn).left) && blue(halvesOf(drawn).right)) { Thread.sleep(forTimeInterval: 0.5) }
        halves = halvesOf(drawn)
        XCTAssertTrue(red(halves.left), "drawn here, its left half red as it is (no script made it green): \(halves)")
        XCTAssertTrue(blue(halves.right), "drawn here, its right half blue as it is (no onload made it green): \(halves)")
        _ = shot("svg-\(kind)")
        drawn.tap()
        let whole = element("picture-alone")
        XCTAssertTrue(whole.waitForExistence(timeout: 30), "the drawing by itself, in \(room)")
        XCTAssertEqual(whole.label, "elsewhere.svg, full size")
        Thread.sleep(forTimeInterval: 2)
        XCTAssertFalse(element("picture-trouble").exists, "the drawing by itself, without trouble, in \(room)")
        halves = halvesOf(whole)
        XCTAssertTrue(red(halves.left) && blue(halves.right), "by itself, drawn as it is: \(halves)")
        _ = shot("svg-\(kind)-alone")
        element("picture-close").tap()
        XCTAssertTrue(whole.waitForNonExistence(timeout: 15), "back in \(room)")
        file.tap()
        XCTAssertTrue(element("file-not-opened").waitForExistence(timeout: 30), "the drawing that cannot be drawn, offered to save or share")
        XCTAssertFalse(app.buttons["QLOverlayDoneButtonAccessibilityIdentifier"].exists, "not opened in QuickLook")
        XCTAssertTrue(app.buttons["file-save-or-share"].exists, "the way to save or share it")
        app.buttons["file-not-opened-close"].tap()
        XCTAssertTrue(element("file-not-opened").waitForNonExistence(timeout: 15), "put away")
    }

    /// Pastes `drawing` into the box of the conversation open, as an SVG, and sends it.
    private func send(_ drawing: Data) {
        UIPasteboard.general.setData(drawing, forPasteboardType: UTType.svg.identifier)
        let composer = element("composer")
        composer.tap()
        let paste = app.menuItems["Paste"]
        for _ in 0 ..< 4 where !paste.exists {
            composer.tap()
            _ = paste.waitForExistence(timeout: 3)
        }
        XCTAssertTrue(paste.exists, "Paste, in iOS's menu")
        paste.tap()
        // (iOS asks before an app reads what another app copied, where it does.)
        for place in [app!, XCUIApplication(bundleIdentifier: "com.apple.springboard")] {
            let allow = place.buttons["Allow Paste"]
            if allow.waitForExistence(timeout: 2) {
                allow.tap()
                break
            }
        }
        XCTAssertTrue(element("picked").waitForExistence(timeout: 30), "the drawing, ready above the box")
        _ = shot("svg-picked")
        app.buttons["send"].tap()
    }

    /// The colours in the middle of the left and the right half of `element` on the screen.
    private func halvesOf(_ element: XCUIElement) -> (left: (red: Int, green: Int, blue: Int), right: (red: Int, green: Int, blue: Int)) {
        let picture = element.screenshot().image
        let middle = picture.size.height / 2
        return (colour(at: CGPoint(x: picture.size.width / 4, y: middle), in: picture),
                colour(at: CGPoint(x: picture.size.width * 3 / 4, y: middle), in: picture))
    }

    /// `png` is the hostile drawing as it is, `width` by `height`: red on its left half, blue on
    /// its right, no green from a script or an onload.
    private func drawnAsItIs(_ png: Data, _ what: String, width: Int, height: Int) {
        guard let picture = UIImage(data: png), let image = picture.cgImage else {
            XCTFail("\(what): a picture")
            return
        }
        XCTAssertEqual(image.width, width, what)
        XCTAssertEqual(image.height, height, what)
        let left = colour(at: CGPoint(x: picture.size.width / 4, y: picture.size.height / 2), in: picture)
        let right = colour(at: CGPoint(x: picture.size.width * 3 / 4, y: picture.size.height / 2), in: picture)
        XCTAssertTrue(red(left) && blue(right), "\(what), red and blue as it is: \(left) \(right)")
    }

    private func red(_ c: (red: Int, green: Int, blue: Int)) -> Bool { c.red > 200 && c.green < 70 && c.blue < 70 }
    private func blue(_ c: (red: Int, green: Int, blue: Int)) -> Bool { c.blue > 200 && c.red < 70 && c.green < 70 }

    /// A file fetched to be looked at is cleared away once it has been, and whatever an
    /// earlier run left is cleared away at the next start: iOS's temporary folder is not
    /// emptied by itself while the app is used, and the copy is the file decrypted.
    func testAFileLookedAtIsClearedAwayAfterwards() async throws {
        let lab = try Lab()
        let run = Lab.run
        let (bo, room, roomId) = try await threeInARoom(lab)
        try await bo.sendFile(Data("3 parts feldspar, 1 part ash".utf8), named: "notes.txt", mime: "text/plain", as: "m.file", to: roomId)
        try await bo.send("those are the notes", to: roomId)
        app.launchArguments += ["--tell-storage"]
        signIn(lab, "ada\(run)", "ada-secret-1")
        accept(room, saying: "those are the notes")
        try await eventually("nothing fetched yet: \(storage)") { self.storage.contains("tmp-media=0") }
        let file = app.descendants(matching: .any).matching(NSPredicate(format: "identifier == 'media' AND label CONTAINS 'notes.txt'")).firstMatch
        XCTAssertTrue(file.waitForExistence(timeout: 30), "the file's message")
        file.tap()
        // Words open in QuickLook, as before (its way to close, an X, is known by this
        // identifier).
        let closing = app.buttons["QLOverlayDoneButtonAccessibilityIdentifier"]
        if !closing.waitForExistence(timeout: 30) {
            shot("sweep-file-not-open")
            keepTree("sweep-file-not-open")
        }
        XCTAssertTrue(closing.exists, "the file, open")
        shot("sweep-file-open")
        // (A first touch may only bring back the bars QuickLook hid.)
        for _ in 0..<3 where closing.exists && closing.isHittable {
            closing.tap()
            _ = closing.waitForNonExistence(timeout: 5)
        }
        if closing.exists { shot("sweep-file-not-closed") }
        XCTAssertFalse(closing.exists, "the file, closed")
        try await eventually("the copy, cleared away once looked at: \(storage)") { self.storage.contains("tmp-media=0") }

        // Left over by a run that was stopped while a file was open: gone at the next start.
        file.tap()
        XCTAssertTrue(closing.waitForExistence(timeout: 30), "the file, open again")
        app.terminate()
        app.launchArguments = ["--mute", "--tell-storage"]
        app.launch()
        XCTAssertTrue(element("composer").waitForExistence(timeout: 60), "the conversation, after a new start")
        try await eventually("what the earlier run left, cleared away") { self.storage.contains("tmp-media=0") }
    }

    /// What was written and not sent is kept in a file of its own that the device's backups
    /// leave out and that is shut while the device is locked, not in the settings (which iOS
    /// backs up as they are); a draft kept in the settings by an earlier build is moved there.
    func testDraftsAreKeptOutOfTheBackups() async throws {
        let lab = try Lab()
        let run = Lab.run
        let (bo, room, roomId) = try await threeInARoom(lab)
        app.launchArguments += ["--tell-storage", "--draft-in-defaults", "@ada\(run):\(bo.server) \(roomId)", "a draft from before"]
        signIn(lab, "ada\(run)", "ada-secret-1")
        accept(room, saying: "the kiln is warm")
        let composer = element("composer")
        try await eventually("the draft from before, in the box") {
            (composer.value as? String ?? "").contains("a draft from before")
        }
        try await eventually("no draft left in the settings: \(storage)") { self.storage.contains("drafts-in-defaults=0") }
        // (Out of the backups; and shut while the device is locked, which a device reports as
        // NSFileProtectionComplete and the simulator, which keeps no protection classes, as none.)
        XCTAssertTrue(storage.contains("drafts-file=backup:excluded,protection:"), storage)
        XCTAssertFalse(storage.contains("protection:NSFileProtectionCompleteUntil"), storage)
        XCTAssertFalse(storage.contains("protection:NSFileProtectionNone"), storage)
        shot("sweep-draft-kept")

        // Come back to after a new start (which opens the conversation that was open): still there.
        app.terminate()
        app.launchArguments = ["--mute", "--tell-storage"]
        app.launch()
        XCTAssertTrue(composer.waitForExistence(timeout: 60), "the conversation, after a new start")
        try await eventually("the draft, kept over a new start") {
            (composer.value as? String ?? "").contains("a draft from before")
        }
        XCTAssertTrue(storage.contains("drafts-in-defaults=0"), storage)
    }

    /// A file of the app's own, in the folder it shares with its extensions, named by its
    /// address in what another app shares, is not taken in: that app could not read it, and
    /// the share extension could. The words that came with it are.
    func testAFileOfTheAppsOwnNamedInAShareIsNotTakenIn() async throws {
        let lab = try Lab()
        let run = Lab.run
        let (_, room, _) = try await threeInARoom(lab)
        signIn(lab, "ada\(run)", "ada-secret-1")
        accept(room, saying: "the kiln is warm")
        app.terminate()
        app.launchArguments = ["--mute", "--share-words", "From another app", "--share-group-file", "kept-\(run).db"]
        app.launch()
        let smaltino = app.cells["Smaltino"]
        XCTAssertTrue(smaltino.waitForExistence(timeout: 30), "Smaltino, in the sheet for sharing")
        smaltino.tap()
        XCTAssertTrue(app.navigationBars["Share to"].waitForExistence(timeout: 45), "the conversations to share to")
        tap(element("share-to \(room)"), until: element("send-to"), "the conversation chosen")
        element("send-to").tap()
        XCTAssertTrue(element("composer").waitForExistence(timeout: 30), "the conversation chosen, open")
        try await eventually("the words, in the box") {
            (self.element("composer").value as? String ?? "").contains("From another app")
        }
        Thread.sleep(forTimeInterval: 2)
        shot("sweep-share-own-file")
        XCTAssertFalse(element("picked").exists, "the app's own file, taken in to be sent")
    }

    /// The address the share extension opens the app at, opened by anyone else (a page, an
    /// app) while nothing was shared, closes nothing: not the conversation, not a sheet.
    func testTheShareAddressOpenedByAnyoneClosesNothing() async throws {
        let lab = try Lab()
        let run = Lab.run
        let (_, room, _) = try await threeInARoom(lab)
        signIn(lab, "ada\(run)", "ada-secret-1")
        accept(room, saying: "the kiln is warm")
        let composer = element("composer")
        XCTAssertTrue(composer.exists, "the conversation, open")
        // (Through the system, as a page or another app would: `app.open` starts the app anew.)
        XCUIDevice.shared.system.open(URL(string: "net.oele.smaltino.share:/shared")!)
        let openIt = XCUIApplication(bundleIdentifier: "com.apple.springboard").buttons["Open"]
        if openIt.waitForExistence(timeout: 3) { openIt.tap() }
        Thread.sleep(forTimeInterval: 4)
        XCTAssertTrue(app.wait(for: .runningForeground, timeout: 10), "the app, in front")
        shot("sweep-share-address")
        XCTAssertTrue(composer.exists, "the conversation, still open")
        XCTAssertFalse(app.navigationBars["Share to"].exists, "no conversations to share to: nothing was shared")
    }

    /// A numbered list that starts at the largest number there is, and a place that may be
    /// off by more than the earth is round, do not stop the app (`--edge-values`): the core
    /// never gives either, but the app is not to depend on that.
    func testNumbersAtTheEdgeDoNotStopTheApp() async throws {
        app.launchArguments += ["--edge-values"]
        app.launch()
        let list = element("edge-list")
        XCTAssertTrue(list.waitForExistence(timeout: 30), "the list, drawn")
        XCTAssertTrue(list.label.contains("1. far"), list.label)
        XCTAssertTrue(list.label.contains("2. further"), list.label)
        let place = element("edge-place")
        XCTAssertTrue(place.exists, "the place, drawn")
        XCTAssertTrue(place.label.contains("52.37000° N"), place.label)
        XCTAssertFalse(place.label.contains("±"), "no uncertainty larger than the earth: \(place.label)")
        shot("sweep-edge-values")
    }

    /// An emoji of someone's own is decoded no larger than it is drawn: a picture of millions
    /// of pixels behind it would otherwise be decoded whole, for a few dozen points of text.
    func testAnEmojiOfSomeonesOwnIsDecodedNoLargerThanItIsDrawn() async throws {
        let lab = try Lab()
        let run = Lab.run
        let (bo, room, roomId) = try await threeInARoom(lab)
        let big = try await bo.uploadMedia(pngOf(.systemOrange, width: 2400, height: 2400), mime: "image/png", named: "big.png")
        try await bo.send("look :big: there", html: "look <img data-mx-emoticon src=\"\(big)\" alt=\":big:\" height=\"32\"> there", to: roomId)
        app.launchArguments += ["--tell-storage"]
        signIn(lab, "ada\(run)", "ada-secret-1")
        accept(room, saying: "there")
        try await eventually("the emoji, drawn") { !self.storage.contains("emoji-pixels=0") }
        shot("sweep-emoji")
        let told = storage.components(separatedBy: "emoji-pixels=").last ?? ""
        let pixels = Int(told.prefix(while: \.isNumber)) ?? 0
        XCTAssertGreaterThan(pixels, 0, storage)
        XCTAssertLessThanOrEqual(pixels, 400, "the emoji, decoded whole: \(storage)")
    }
}

/// A part of an address, with what would end it written out.
private func escaped(_ text: String) -> String {
    text.addingPercentEncoding(withAllowedCharacters: .alphanumerics) ?? text
}

/// An SVG drawing 120 by 60: red on its left half, blue on its right (as the web's and
/// Android's tests have it).
private let svgDrawing =
    "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!-- a drawing -->\n<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"120\" height=\"60\">"
    + "<rect width=\"60\" height=\"60\" fill=\"#f00\"/><rect x=\"60\" width=\"60\" height=\"60\" fill=\"#00f\"/></svg>"

/// The same drawing without a size of its own (only its viewBox's shape, 2:1), with what must
/// never run or be fetched: a script and an onload that would each turn a half of it green,
/// and pictures, a style sheet, a font, another drawing and a page at `port` on this machine,
/// over http and https.
private func svgHostile(_ port: Int) -> String {
    let at = "127.0.0.1:\(port)"
    return "<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:xlink=\"http://www.w3.org/1999/xlink\" viewBox=\"0 0 40 20\""
        + " onload=\"document.getElementById('right').setAttribute('fill', '#0f0'); fetch('http://\(at)/onload')\">"
        + "<style>@import url(\"http://\(at)/import.css\"); @font-face { font-family: far; src: url(\"http://\(at)/font.woff\") }"
        + " text { font-family: far }</style>"
        + "<rect id=\"left\" width=\"20\" height=\"20\" fill=\"#f00\"/><rect id=\"right\" x=\"20\" width=\"20\" height=\"20\" fill=\"#00f\"/>"
        + "<script>document.getElementById('left').setAttribute('fill', '#0f0'); fetch('http://\(at)/script');</script>"
        + "<image href=\"http://\(at)/leak.png\" width=\"40\" height=\"20\"/>"
        + "<image xlink:href=\"https://\(at)/old.png\" width=\"40\" height=\"20\"/>"
        + "<use href=\"http://\(at)/other.svg#x\"/>"
        + "<text x=\"1\" y=\"19\" font-size=\"1\">far</text>"
        + "<foreignObject width=\"1\" height=\"1\"><iframe xmlns=\"http://www.w3.org/1999/xhtml\" src=\"http://\(at)/frame\"></iframe></foreignObject>"
        + "</svg>"
}

/// A drawing cut off in its middle, which cannot be drawn.
private let svgBroken = "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"10\" height=\"10\"><rect"

/// A listener on this machine's own address (127.0.0.1), at a port of its own, that counts who
/// connects to it: where every address a hostile drawing names leads. (The simulator's apps
/// share the Mac's network: what the app would fetch from there would come here.)
private final class Listener: @unchecked Sendable {
    let port: Int
    private let socket: Int32
    private let lock = NSLock()
    private var connections = 0

    init() throws {
        let listening = Darwin.socket(AF_INET, SOCK_STREAM, 0)
        var address = sockaddr_in()
        address.sin_len = UInt8(MemoryLayout<sockaddr_in>.size)
        address.sin_family = sa_family_t(AF_INET)
        address.sin_port = 0
        address.sin_addr.s_addr = inet_addr("127.0.0.1")
        var size = socklen_t(MemoryLayout<sockaddr_in>.size)
        let bound = listening >= 0 && withUnsafeMutablePointer(to: &address) { at in
            at.withMemoryRebound(to: sockaddr.self, capacity: 1) {
                bind(listening, $0, size) == 0 && listen(listening, 64) == 0 && getsockname(listening, $0, &size) == 0
            }
        }
        guard bound else {
            close(listening)
            throw NoListener()
        }
        socket = listening
        port = Int(UInt16(bigEndian: address.sin_port))
        Thread.detachNewThread { [weak self] in
            while true {
                let connection = accept(listening, nil, nil)
                guard connection >= 0 else { return }
                close(connection)
                guard let self else { return }
                self.lock.withLock { self.connections += 1 }
            }
        }
    }

    /// Said where no listener could be started.
    struct NoListener: Error {}

    /// How many have connected to it.
    var heard: Int { lock.withLock { connections } }

    /// Connects to it once, as the test itself.
    func knock() throws {
        let knocking = Darwin.socket(AF_INET, SOCK_STREAM, 0)
        defer { close(knocking) }
        var address = sockaddr_in()
        address.sin_len = UInt8(MemoryLayout<sockaddr_in>.size)
        address.sin_family = sa_family_t(AF_INET)
        address.sin_port = UInt16(port).bigEndian
        address.sin_addr.s_addr = inet_addr("127.0.0.1")
        let connected = withUnsafePointer(to: &address) {
            $0.withMemoryRebound(to: sockaddr.self, capacity: 1) { connect(knocking, $0, socklen_t(MemoryLayout<sockaddr_in>.size)) }
        }
        XCTAssertEqual(connected, 0, "a knock at the listener")
    }

    func stop() {
        shutdown(socket, SHUT_RDWR)
        close(socket)
    }
}

/// Listens to a timeline, for the small version of the drawing the user sent into it.
private final class DrawingsHeard: TimelineListener, @unchecked Sendable {
    private let lock = NSLock()
    private var items: [TimelineItem] = []

    func onUpdate(items: [TimelineItem]) { lock.withLock { self.items = items } }

    /// Where the small version is of the SVG drawing the user sent (someone else, to this
    /// timeline's account), once it is here.
    func smallOfTheUsersDrawing() -> String? {
        lock.withLock {
            for item in items {
                guard case let .event(_, _, _, _, _, _, _, own, body, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _) = item, !own,
                      case let .media(_, _, _, _, _, thumbnail, mime, _, _, _, _, _, _) = body, mime == "image/svg+xml",
                      let thumbnail else { continue }
                return thumbnail
            }
            return nil
        }
    }
}
