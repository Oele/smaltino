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
        XCTAssertTrue(line.waitForExistence(timeout: 30), "the line of Cy's invitation")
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
