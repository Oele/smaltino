import XCTest

/// "Share" in another app, smaltino chosen (ios/SmaltinoShare, ShareInbox.swift, SendTo.swift):
/// the app comes with the list of conversations and, over it, those to send it to, whatever
/// was open (also when the share starts the app, which comes back to the conversation open
/// before at any other start); several can be ticked, and "Send to 2 conversations" sends
/// it to each, how it went in each is said, and a touch on one opens it. One alone ticked:
/// "Open in conversation" opens it with the words in its box and the file laid ready above
/// it, and nothing goes before "Send". As on Android. Through other apps (Safari, and
/// Photos with a HEIC photo and a Live Photo of ours: scripts/ios.sh puts them in every
/// simulator), and through iOS's own sheet offered by the app itself (`--share-link`,
/// `--share-words`, `--share-picture`, and `--share-slowly` for what is handed over only
/// after the app was opened for it; a build for testing only).
final class ShareTests: AppTest {
    private let safari = XCUIApplication(bundleIdentifier: "com.apple.mobilesafari")
    private let photos = XCUIApplication(bundleIdentifier: "com.apple.mobileslideshow")

    /// A page shared from Safari on a device, as it came over twice (2026-11-23): once as a
    /// link with Safari's mark of a share, once as words without it and with `:` written
    /// `%3A`. (Of nobody's: example.org.)
    private let marked = "https://www.example.org/search?q=ios+dark+mode&client=safari&sca_esv=a:b&hl=en&utm_campaign=safari_share_1"
    private let unmarked = "https://www.example.org/search?q=ios+dark+mode&client=safari&sca_esv=a%3Ab&hl=en"

    /// For a failure that a picture does not explain: the screen's elements, as a file
    /// beside the pictures.
    private func keepTree(_ name: String, of other: XCUIApplication) {
        guard let folder = ProcessInfo.processInfo.environment["SMALTINO_SHOTS"], !folder.isEmpty else { return }
        let url = URL(fileURLWithPath: folder, isDirectory: true)
        try? FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
        try? other.debugDescription.write(to: url.appendingPathComponent("\(name).txt"), atomically: true, encoding: .utf8)
    }

    /// Ada, who uses the app, as she acts through the API (`twoRooms`).
    private var ada: Someone?

    /// Someone for the app (Ada) in two rooms of Ben's, signed in; gives Ben and the rooms.
    private func twoRooms(_ lab: Lab) async throws -> (ben: Someone, studio: String, studioId: String, yard: String, yardId: String) {
        let run = Lab.run
        let ada = try await lab.register("ada\(run)", "ada-secret-1", signedIn: true)
        self.ada = ada
        let ben = try await lab.register("ben\(run)", "ben-secret-1", signedIn: true)
        let studio = "Studio \(run)"
        let yard = "Yard \(run)"
        let studioId = try await ben.createRoom(named: studio, invite: [ada.userId])
        let yardId = try await ben.createRoom(named: yard, invite: [ada.userId])
        try await ada.join(studioId)
        try await ada.join(yardId)
        try await ben.send("Anything for the studio?", to: studioId)
        signIn(lab, "ada\(run)", "ada-secret-1")
        XCTAssertTrue(app.buttons["room \(studio)"].waitForExistence(timeout: 60), "the rooms")
        return (ben, studio, studioId, yard, yardId)
    }

    /// Chooses smaltino in iOS's sheet for sharing, shown by `host`.
    private func chooseSmaltino(in host: XCUIApplication, _ picture: String) {
        let smaltino = host.cells["Smaltino"]
        if !smaltino.waitForExistence(timeout: 20) { keepTree("\(picture)-tree", of: host) }
        XCTAssertTrue(smaltino.exists, "Smaltino, in the sheet for sharing")
        shot(picture)
        smaltino.tap()
    }

    /// The app has come to the front with the list, and over it the conversations to send
    /// what was shared to; no conversation is open, whichever was before.
    private func waitsForConversations(_ picture: String, timeout: TimeInterval = 30) {
        XCTAssertTrue(app.wait(for: .runningForeground, timeout: 30), "the app, opened for what was shared")
        let choosing = app.navigationBars["Share to"]
        if !choosing.waitForExistence(timeout: timeout) {
            shot("\(picture)-no-choice")
            keepTree("\(picture)-no-choice", of: app)
        }
        XCTAssertTrue(choosing.exists, "the conversations to share to")
        // (The box for words of one's own is a forward's: what is shared has its own.)
        XCTAssertFalse(element("forward-words").exists, "no box here")
        // (Where a conversation was open, the list slides back in a moment after.)
        if !element("composer").waitForNonExistence(timeout: 10) { shot("\(picture)-still-in-a-conversation") }
        XCTAssertFalse(element("composer").exists, "a conversation, still open with something shared waiting")
        // ("Send", out of reach, readable: SendTo.swift.)
        answerOutOfReach("Send", "\(picture): sending, before a conversation is chosen")
        shot(picture)
    }

    /// Ticks those conversations where what was shared is to go, and sends it there.
    private func sendShared(to rooms: [String], _ picture: String? = nil) {
        for room in rooms { tap(element("share-to \(room)"), until: element("send-to"), "\(room), ticked") }
        let send = element("send-to")
        let words = "Send to \(rooms.count) conversations"
        let saying = app.buttons.matching(NSPredicate(format: "identifier == 'send-to' AND label == %@", words)).firstMatch
        XCTAssertTrue(saying.waitForExistence(timeout: 10), "how many, on the way to send")
        if let picture { shot(picture) }
        send.tap()
    }

    /// Ticks the one conversation where what was shared is to go, and opens it, with what
    /// was shared waiting there: nothing is sent yet.
    private func openShared(in room: String, _ picture: String? = nil) {
        tap(element("share-to \(room)"), until: element("send-to"), "\(room), ticked")
        let saying = app.buttons.matching(NSPredicate(format: "identifier == 'send-to' AND label == %@", "Open in conversation")).firstMatch
        XCTAssertTrue(saying.waitForExistence(timeout: 10), "that it opens there, on the way")
        if let picture { shot(picture) }
        element("send-to").tap()
        XCTAssertTrue(element("composer").waitForExistence(timeout: 30), "the conversation chosen, open")
    }

    /// What the box of the open conversation holds.
    private func boxSays() -> String {
        (element("composer").value as? String ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
    }

    /// The content of the latest event the room has of `type`, as Ben sees it.
    private func latest(_ msgtype: String, in roomId: String, as ben: Someone) async throws -> [String: Any]? {
        try await ben.events(in: roomId).lazy
            .compactMap { $0["content"] as? [String: Any] }
            .first { $0["msgtype"] as? String == msgtype }
    }

    func testWordsAndAPictureHandedOverLateGoToTheConversationsChosen() async throws {
        let lab = try Lab()
        let (ben, studio, studioId, yard, yardId) = try await twoRooms(lab)

        // A conversation is open; and what is shared is there only seconds after the app was
        // opened for it (the extension opens it first, in this build): the list, with the
        // conversations to send it to, once it has come (not before: the address alone, which
        // anyone may open, closes nothing).
        tap(app.buttons["room \(yard)"], until: element("composer"), "a conversation, open")
        app.terminate()
        app.launchArguments = ["--mute", "--share-words", "The glaze for Friday", "--share-picture", "kiln-plan.png",
                               "--share-slowly", "8"]
        app.launch()
        XCTAssertTrue(element("composer").waitForExistence(timeout: 60), "the conversation, open again after a new start")
        chooseSmaltino(in: app, "share-sheet")
        let chosen = Date()
        waitsForConversations("share-waits", timeout: 45)
        XCTAssertGreaterThan(Date().timeIntervalSince(chosen), 6, "the choice, before what was shared was handed over")
        try await Task.sleep(for: .seconds(2))
        let early = try await latest("m.image", in: studioId, as: ben)
        XCTAssertNil(early, "something sent before Send")

        // Both conversations: the picture with the words under it, in each; how it went in each.
        sendShared(to: [studio, yard], "share-picker")
        let summary = app.navigationBars["Sent to 2 conversations"]
        XCTAssertTrue(summary.waitForExistence(timeout: 60), "how it went, in both")
        XCTAssertTrue(element("sent-to \(studio)").exists, "the studio, in what it says")
        XCTAssertTrue(element("sent-to \(yard)").exists, "the yard, in what it says")
        shot("share-sent-summary")
        for roomId in [studioId, yardId] {
            try await eventually("the picture, at the lab", seconds: 60) {
                try await self.latest("m.image", in: roomId, as: ben) != nil
            }
            let sent = try await latest("m.image", in: roomId, as: ben) ?? [:]
            XCTAssertEqual(sent["filename"] as? String ?? sent["body"] as? String, "kiln-plan.png", "the picture's name")
            XCTAssertEqual(sent["body"] as? String, "The glaze for Friday", "the words, under the picture")
        }
        // A touch on one opens it.
        tap(element("sent-to \(studio)"), until: element("composer"), "the studio, opened from what it says")
        XCTAssertTrue(app.navigationBars[studio].waitForExistence(timeout: 15) || showing(studio).exists, "the studio")
        shot("share-sent")

        // Ben's hall, where only moderators may write: the server refuses what Ada sends there.
        let hall = "Hall \(Lab.run)"
        let made = try await lab.call("POST", "/_matrix/client/v3/createRoom", [
            "name": hall, "preset": "private_chat", "invite": [ada!.userId],
            "power_level_content_override": ["events_default": 50],
        ], token: ben.token)
        try await ada!.join(made["room_id"] as! String)

        // Dark, words alone, to both again, and to the hall, which says why not in plain
        // words (not the server's, which go to the logs).
        app.terminate()
        app.launchArguments = ["--mute", "-brightness", "dark", "--share-words", "Kiln at noon"]
        app.launch()
        XCTAssertTrue(element("composer").waitForExistence(timeout: 60), "the studio, open again after a new start")
        chooseSmaltino(in: app, "share-sheet-dark")
        waitsForConversations("share-waits-dark", timeout: 45)
        sendShared(to: [studio, yard, hall], "share-picker-dark")
        let refused = app.navigationBars["Not sent to 1 of 3 conversations"]
        XCTAssertTrue(refused.waitForExistence(timeout: 60), "how it went, in all three")
        let why = "Not sent: you may not send there, or you left it."
        let said = app.descendants(matching: .any).matching(NSPredicate(format: "label CONTAINS %@", why)).firstMatch
        XCTAssertTrue(said.waitForExistence(timeout: 15), "why not, in the hall")
        XCTAssertFalse(app.descendants(matching: .any).matching(NSPredicate(format: "label CONTAINS 'M_FORBIDDEN'")).firstMatch.exists,
                       "the server's words, shown")
        shot("share-sent-summary-dark")
        for roomId in [studioId, yardId] {
            try await eventually("the words, at the lab", seconds: 60) {
                try await self.latest("m.text", in: roomId, as: ben)?["body"] as? String == "Kiln at noon"
            }
        }
        element("sent-done").tap()
        XCTAssertTrue(refused.waitForNonExistence(timeout: 15), "what it said, put away")
        if element("composer").exists { app.navigationBars.buttons.firstMatch.tap() }
        let row = app.buttons["room \(hall)"]
        try await eventually("the refused share in the hall's preview") {
            row.isHittable && row.label.contains("Not sent: Kiln at noon")
        }
        shot("share-refused-preview")
    }

    func testALinkGivenAlsoAsWordsIsLaidReadyOnce() async throws {
        let lab = try Lab()
        let (ben, studio, studioId, yard, _) = try await twoRooms(lab)

        // The page as a link and as words that are nothing but its address again: the link once.
        app.terminate()
        app.launchArguments = ["--mute", "--share-link", marked, "--share-words", unmarked]
        app.launch()
        XCTAssertTrue(app.buttons["room \(studio)"].waitForExistence(timeout: 60), "the rooms, after a new start")
        chooseSmaltino(in: app, "share-link-sheet")
        waitsForConversations("share-link-waits")
        openShared(in: studio, "share-open-one")
        try await eventually("the link, in the box") { self.boxSays().contains("example.org") }
        shot("share-link-once")
        XCTAssertEqual(boxSays(), marked, "the box, with the link once")
        try await Task.sleep(for: .seconds(2))
        let early = try await latest("m.text", in: studioId, as: ben)?["body"] as? String
        XCTAssertEqual(early, "Anything for the studio?", "something sent before Send")
        app.buttons["send"].tap()
        try await eventually("the link, at the lab", seconds: 60) {
            try await self.latest("m.text", in: studioId, as: ben)?["body"] as? String == self.marked
        }

        // Words that say more than the link, and hold it: the words, with the link once
        // (dark, for the pictures).
        let words = "Read this one: \(unmarked)"
        app.terminate()
        app.launchArguments = ["--mute", "-brightness", "dark", "--share-link", marked, "--share-words", words]
        app.launch()
        XCTAssertTrue(element("composer").waitForExistence(timeout: 60), "the conversation, open again after a new start")
        chooseSmaltino(in: app, "share-words-sheet")
        waitsForConversations("share-words-waits")
        openShared(in: yard, "share-open-one-dark")
        try await eventually("the words, in the box") { self.boxSays().contains("Read this one") }
        shot("share-words-with-link-dark")
        XCTAssertEqual(boxSays(), words, "the box, with the words and the link in them once")
    }

    func testALinkSharedFromSafariIsLaidReadyInTheConversationChosen() async throws {
        let lab = try Lab()
        let (ben, studio, studioId, yard, _) = try await twoRooms(lab)
        let link = lab.url + "/_matrix/client/versions?for=\(Lab.run)"

        // A conversation open when the app leaves the screen: the list all the same.
        tap(app.buttons["room \(yard)"], until: element("composer"), "a conversation, open")
        safari.launch()
        let address = safari.textFields["TabBarItemTitle"]
        XCTAssertTrue(address.waitForExistence(timeout: 30), "Safari's address")
        address.tap()
        safari.typeText(link + "\n")
        XCTAssertTrue(safari.staticTexts.matching(NSPredicate(format: "label CONTAINS %@", "versions")).firstMatch
            .waitForExistence(timeout: 30), "the page")
        let menu = safari.buttons["MoreMenuButton"]
        XCTAssertTrue(menu.waitForExistence(timeout: 10), "Safari's menu of the page")
        menu.tap()
        let share = safari.buttons["Share"]
        if !share.waitForExistence(timeout: 10) { keepTree("safari-menu-tree", of: safari) }
        share.tap()
        chooseSmaltino(in: safari, "share-from-safari")
        waitsForConversations("share-safari-waits")

        openShared(in: studio)
        try await eventually("the link, in the box") { self.boxSays().contains(link) }
        shot("share-link-laid-ready")
        XCTAssertEqual(boxSays(), link, "the box, with the link once")
        app.buttons["send"].tap()
        try await eventually("the link, at the lab", seconds: 60) {
            try await self.latest("m.text", in: studioId, as: ben)?["body"] as? String == link
        }
    }

    func testPhotosSharedFromPhotosAreLaidReadyOrCancelled() async throws {
        let lab = try Lab()
        let (ben, studio, studioId, yard, _) = try await twoRooms(lab)

        // The app not running, a conversation open when it last ran, and a HEIC photo shared:
        // the share starts the app, which shows the list and not that conversation; the photo
        // goes as a JPEG.
        tap(app.buttons["room \(yard)"], until: element("composer"), "a conversation, open")
        app.terminate()
        sharePhoto(Self.heic, "share-heic-from-photos")
        waitsForConversations("share-heic-waits", timeout: 60)
        openShared(in: studio)
        XCTAssertTrue(element("picked").waitForExistence(timeout: 30), "the photo, ready above the box")
        shot("share-heic-laid-ready")
        app.buttons["send"].tap()
        try await eventually("the photo, at the lab", seconds: 60) {
            try await self.latest("m.image", in: studioId, as: ben) != nil
        }
        let sent = try await latest("m.image", in: studioId, as: ben) ?? [:]
        XCTAssertEqual((sent["info"] as? [String: Any])?["mimetype"] as? String, "image/jpeg", "the photo, as a JPEG")

        // A Live Photo, with that conversation open in the app out of sight: the list again,
        // and the picture of it laid ready in the conversation chosen.
        sharePhoto(Self.live, "share-live-from-photos")
        waitsForConversations("share-live-waits")
        openShared(in: yard)
        XCTAssertTrue(element("picked").waitForExistence(timeout: 30), "the Live Photo's picture, ready above the box")
        shot("share-live-laid-ready")
        app.navigationBars.buttons.firstMatch.tap()
        XCTAssertTrue(app.buttons["room \(studio)"].waitForExistence(timeout: 30), "the rooms again")

        // Shared, and then not after all: "Cancel", and nothing is sent.
        let before = try await ben.events(in: studioId).count
        sharePhoto(Self.heic, "share-heic-again")
        waitsForConversations("share-cancel-waits")
        let choosing = app.navigationBars["Share to"]
        // (A touch while the app is still coming to the front can be lost.)
        for _ in 0..<3 where choosing.exists {
            element("share-cancel").tap()
            if choosing.waitForNonExistence(timeout: 5) { break }
        }
        if choosing.exists { shot("share-photo-not-cancelled") }
        XCTAssertFalse(choosing.exists, "the choice, cancelled")
        tap(app.buttons["room \(studio)"], until: element("composer"), "a conversation, after cancelling")
        XCTAssertFalse(element("picked").waitForExistence(timeout: 5), "a photo laid ready after cancelling")
        let after = try await ben.events(in: studioId).count
        XCTAssertEqual(after, before, "something sent after cancelling")
    }

    /// Our photos in the simulator's library (scripts/ios.sh): a HEIC one, and a Live Photo.
    private static let heic = NSPredicate(format: "label BEGINSWITH 'Photo,' AND label CONTAINS '2025'")
    private static let live = NSPredicate(format: "label BEGINSWITH 'Live Photo' AND label CONTAINS '2025'")

    /// Opens Photos, the photo of ours that `which` finds, and shares it with smaltino.
    private func sharePhoto(_ which: NSPredicate, _ picture: String) {
        photos.launch()
        // Photos' "What's New", over a fresh simulator's library, can come up seconds after the
        // library, over its grid, where a touch meant for a photo goes to it: put away
        // whenever it shows.
        let welcome = photos.buttons["Continue"]
        func putAwayWelcome() {
            guard welcome.exists else { return }
            welcome.tap()
            _ = welcome.waitForNonExistence(timeout: 5)
        }
        if welcome.waitForExistence(timeout: 5) { putAwayWelcome() }
        // (Started again, Photos may come back to the photo it showed last: back to all of them.)
        let share = photos.buttons["Share"]
        for _ in 0..<3 where share.waitForExistence(timeout: 3) {
            let back = photos.navigationBars.buttons.firstMatch
            guard back.exists else { break }
            back.tap()
            _ = share.waitForNonExistence(timeout: 5)
        }
        let grid = photos.images.matching(identifier: "PXGGridLayout-Info")
        if !grid.firstMatch.waitForExistence(timeout: 30) { keepTree("\(picture)-photos-tree", of: photos) }
        XCTAssertTrue(grid.firstMatch.exists, "the photos")
        let photo = grid.matching(which).firstMatch
        if !photo.waitForExistence(timeout: 10) {
            putAwayWelcome()
            if !photo.waitForExistence(timeout: 10) { keepTree("\(picture)-grid-tree", of: photos) }
        }
        XCTAssertTrue(photo.exists, "our photo, in Photos")
        putAwayWelcome()
        photo.tap()
        // (A touch can be lost, to "What's New" come up late or to the grid still settling: the
        // grid stays, and the photo is touched again.)
        for _ in 0..<3 where !share.waitForExistence(timeout: 8) {
            putAwayWelcome()
            guard photo.exists && photo.isHittable else { break }
            photo.tap()
        }
        if !share.waitForExistence(timeout: 15) { keepTree("\(picture)-photo-tree", of: photos) }
        share.tap()
        chooseSmaltino(in: photos, picture)
    }
}
