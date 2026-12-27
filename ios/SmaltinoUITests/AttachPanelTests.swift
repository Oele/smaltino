import UIKit
import XCTest

#if targetEnvironment(simulator)

/// The panel behind the plus beside the box (AttachPanel.swift), as on Android and the web: it
/// comes up from below with the device's newest photos and videos at its top, the camera's
/// tile first, and round buttons under them; two photos chosen there are added to the
/// message at once, as iOS's picker adds them; drawn up, the photos are a grid; it goes when
/// swiped down or touched beside. Each button does what its item in the menu did. Where the
/// photos are not allowed, a tile in their place asks for them; where only some are, those
/// show, with a tile to choose more. And how it looks, in light, dark and black.
///
/// The photos and the video of the test's own are put in the simulator's library by the app,
/// started with `--test-photos` (taken on a day in 2024, older than those scripts/ios.sh puts
/// there). scripts/ios.sh allows the app the whole library; each test here takes that back
/// first (`resetAuthorizationStatus`), so that the panel opens with the tile in the photos' place,
/// touches that, and answers what iOS asks then.
final class AttachPanelTests: RoomTest {
    private let springboard = XCUIApplication(bundleIdentifier: "com.apple.springboard")

    /// Our two photos in the panel, and our video.
    private var ourPhotos: XCUIElementQuery {
        app.buttons.matching(NSPredicate(format: "identifier == 'recent-photo' AND value CONTAINS '2024'"))
    }

    private var ourVideo: XCUIElement {
        app.buttons.matching(NSPredicate(format: "identifier == 'recent-video' AND value CONTAINS '2024'")).firstMatch
    }

    /// Someone for the app in a room of someone else's, with a message there, signed in and
    /// in the conversation; the photos not the app's, until asked for in the panel. Gives the other
    /// one, the room and its ID.
    private func conversation(_ me: String, with other: String, _ said: String,
                              arguments: [String] = ["--test-photos"]) async throws -> (other: Someone, room: String, roomId: String) {
        let lab = try Lab()
        let run = Lab.run
        try await lab.register("\(me)\(run)", "\(me)-secret-1")
        let them = try await lab.register("\(other)\(run)", "\(other)-secret-1", signedIn: true)
        let room = "Glazes \(run)"
        let roomId = try await them.createRoom(named: room, invite: ["@\(me)\(run):\(them.server)"])
        try await them.send(said, to: roomId)
        // A question for the photos left open by a test that failed: answered, and the app
        // ended, before they are taken back; else that answer comes after and stays.
        let leftOpen = springboard.buttons.matching(identifier: "kTCCServicePhotos-deny-button").element(boundBy: 0)
        if leftOpen.exists { leftOpen.tap() }
        app.terminate()
        app.resetAuthorizationStatus(for: .photos)
        app.launchArguments += arguments
        signIn(lab, "\(me)\(run)", "\(me)-secret-1")
        accept(room, saying: said)
        return (them, room, roomId)
    }

    /// Opens the panel behind the plus.
    private func openPanel(_ what: String = "the panel behind the plus") {
        tap(element("attach"), until: element("attach-panel"), what)
    }

    /// Opens the panel, which asks nothing by itself: the tile in the photos' place does, at a
    /// touch. Answers iOS's question whether the app may see the photos then: "Allow Full Access"
    /// (`allow`), "Select Photos" (`limited`) or "Don't Allow" (`deny`), by the names iOS gives
    /// them; a second question of the same kind the same way, where iOS asks one.
    private func openPanel(answering answer: String, picture name: String) {
        openPanel()
        // (Each holds a button of the same name: the outer one is touched.)
        let button = springboard.buttons.matching(identifier: "kTCCServicePhotos-\(answer)-button").element(boundBy: 0)
        let tile = element("photos-allow")
        // All of them allowed already, where taking that back did not hold: nothing to answer.
        if answer == "allow", !tile.waitForExistence(timeout: 10), app.buttons.matching(identifier: "recent-photo").firstMatch.exists,
           !element("photos-more").exists {
            return
        }
        XCTAssertTrue(tile.waitForExistence(timeout: 10), "the tile in the photos' place")
        XCTAssertFalse(button.waitForExistence(timeout: 2), "asked before the tile was touched")
        // SpringBoard presents this question over the sheet. Retrying a tap on the app
        // while it is covered lets XCTest dismiss that interruption on our behalf.
        tile.tap()
        if !button.waitForExistence(timeout: 20) {
            keepTree("\(name)-springboard", of: springboard)
            keepTree("\(name)-app", of: app)
            shot("\(name)-not-asked")
            return XCTFail("iOS's question for the photos, with \(answer)")
        }
        shot(name)
        button.tap()
        _ = button.waitForNonExistence(timeout: 5)
        if button.waitForExistence(timeout: 2) {
            shot("\(name)-again")
            button.tap()
            _ = button.waitForNonExistence(timeout: 10)
        }
    }

    /// All the photos allowed again, as scripts/ios.sh left them, for the tests after this one
    /// in the same simulator: taken back, and allowed when iOS asks in the panel.
    private func allowAllAgain(_ room: String) async throws {
        app.resetAuthorizationStatus(for: .photos)
        app.launchArguments = app.launchArguments.filter { $0 != "--forget-everything" }
        app.launch()
        try await backIn(room)
        openPanel(answering: "allow", picture: "allowed-again")
        swipeDown(element("attach-panel"))
        _ = element("attach-panel").waitForNonExistence(timeout: 10)
    }

    /// Back in the conversation of `room` after the app was started again: it opens again the
    /// conversation that was open, or the list, from which it is opened.
    private func backIn(_ room: String) async throws {
        let row = app.buttons["room \(room)"]
        try await eventually("the conversation, or the list", seconds: 60) { element("attach").exists || row.exists }
        if !element("attach").exists { tap(row, until: element("attach"), "the conversation of \(room)") }
    }

    /// Swipes the panel down from its top edge, as a hand puts it away.
    private func swipeDown(_ panel: XCUIElement) {
        let top = panel.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0)).withOffset(CGVector(dx: 0, dy: 8))
        top.press(forDuration: 0.1, thenDragTo: app.windows.firstMatch.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.98)),
                  withVelocity: .fast, thenHoldForDuration: 0)
    }

    /// Draws the panel up from its top edge: all the way up.
    private func drawUp(_ panel: XCUIElement) {
        let top = panel.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0)).withOffset(CGVector(dx: 0, dy: 8))
        top.press(forDuration: 0.1, thenDragTo: app.windows.firstMatch.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.05)),
                  withVelocity: .slow, thenHoldForDuration: 0.2)
    }

    func testTwoRecentPhotosAreAddedAtOnceAndThePanelGoes() async throws {
        let question = "which glaze did you use?"
        let caption = "these two glazes"
        let (vic, _, roomId) = try await conversation("una", with: "vic", question)
        let events = try await vic.events(in: roomId)
        let original = try XCTUnwrap(events.first { content($0)["body"] as? String == question }?["event_id"] as? String)
        press(message(question), until: element("action-reply"), "answer with the two photos")
        element("action-reply").tap()

        // From below, iOS asking for the photos once the tile in their place is touched: all of
        // them allowed.
        openPanel(answering: "allow", picture: "attach-asked-full")
        let panel = element("attach-panel")
        XCTAssertTrue(showing("Photos & videos").exists, "its heading")

        // The buttons, four to a row, their names under them, in this order.
        let ids = ["attach-pictures", "attach-photo", "attach-video", "attach-file", "attach-poll", "attach-location", "attach-formatting"]
        XCTAssertEqual(ids.map { element($0).label }, ["Gallery", "Camera", "Video", "File", "Poll", "Location", "Formatting"])
        let frames = ids.map { element($0).frame }
        for at in 1..<4 {
            XCTAssertEqual(frames[at].midY, frames[0].midY, accuracy: 1, "\(ids[at]) in the first row")
            XCTAssertGreaterThan(frames[at].minX, frames[at - 1].maxX - 1, "\(ids[at]) after \(ids[at - 1])")
        }
        for at in 4..<7 {
            XCTAssertGreaterThan(frames[at].minY, frames[0].maxY - 1, "\(ids[at]) in the second row")
            XCTAssertEqual(frames[at].minX, frames[at - 4].minX, accuracy: 1, "\(ids[at]) under \(ids[at - 4])")
        }

        // The newest photos and videos in a row: the camera's tile first, ours among them, the
        // video (taken after the photos) before them, saying how long it is.
        XCTAssertTrue(element("recent-camera").exists, "the camera's tile")
        try await eventually("our two photos and our video, in the row") { ourPhotos.count == 2 && ourVideo.exists }
        let row = app.buttons.matching(NSPredicate(format: "identifier BEGINSWITH 'recent-'"))
        let order = (0..<row.count).map { row.element(boundBy: $0) }.map { "\($0.label) (\($0.value as? String ?? ""))" }
        XCTAssertEqual(order.first, "Take a photo ()", "the camera's tile first: \(order)")
        let video = order.firstIndex { $0.hasPrefix("Video") && $0.contains("2024") }
        let photos = order.indices.filter { order[$0].hasPrefix("Photo") && order[$0].contains("2024") }
        XCTAssertNotNil(video, "our video in the row: \(order)")
        XCTAssertEqual(photos.count, 2, "our photos in the row: \(order)")
        XCTAssertTrue(photos.allSatisfy { $0 > video ?? .max }, "newest first, the video before the photos: \(order)")
        XCTAssertEqual(ourVideo.label, "Video, 0:02", "the video says how long it is")
        XCTAssertEqual(ourPhotos.firstMatch.label, "Photo")
        XCTAssertGreaterThan(element("recent-camera").frame.maxY, panel.frame.minY, "the row in the panel")
        XCTAssertLessThan(element("recent-camera").frame.maxY, frames[0].minY, "the row over the buttons")
        shot("attach-panel")

        // Two chosen: each marked, and the way to add them says how many.
        let first = ourPhotos.element(boundBy: 0)
        let second = ourPhotos.element(boundBy: 1)
        first.tap()
        second.tap()
        XCTAssertTrue(first.isSelected, "the first, chosen")
        XCTAssertTrue(second.isSelected, "the second, chosen")
        XCTAssertFalse(ourVideo.isSelected, "the video, not")
        let add = element("attach-add")
        XCTAssertTrue(add.waitForExistence(timeout: 10), "the way to add them")
        XCTAssertEqual(add.label, "Add 2")
        // Touched again, no longer chosen; and chosen again.
        second.tap()
        XCTAssertFalse(second.isSelected, "the second, no longer chosen")
        XCTAssertEqual(add.label, "Add 1")
        second.tap()
        XCTAssertEqual(add.label, "Add 2")
        shot("attach-chosen")

        // Drawn up: a grid of them, those chosen still chosen.
        drawUp(panel)
        XCTAssertTrue(element("recent-grid").waitForExistence(timeout: 10), "the photos as a grid")
        XCTAssertTrue(ourPhotos.element(boundBy: 0).isSelected && ourPhotos.element(boundBy: 1).isSelected, "both still chosen")
        let tiles = app.buttons.matching(NSPredicate(format: "identifier == 'recent-photo' OR identifier == 'recent-video'"))
        XCTAssertGreaterThanOrEqual(tiles.count, 3, "ours and the simulator's")
        if tiles.count >= 2 {
            let (a, b) = (tiles.element(boundBy: 0).frame, tiles.element(boundBy: 1).frame)
            XCTAssertEqual(a.midY, b.midY, accuracy: 1, "side by side in the grid")
            XCTAssertEqual(a.width, a.height, accuracy: 1, "square")
        }
        shot("attach-grid")

        // Added: the panel goes, and both lie ready above the box, as iOS's picker's do.
        add.tap()
        XCTAssertTrue(panel.waitForNonExistence(timeout: 10), "the panel gone")
        try await eventually("both photos, ready above the box", seconds: 30) {
            app.descendants(matching: .any).matching(identifier: "picked").count == 2
        }
        shot("attach-picked")
        write(caption, in: "composer")
        app.buttons["send"].tap()
        try await eventually("both photos at Vic, as they are (1200 by 900)", seconds: 60) {
            let contents = try await vic.events(in: roomId).map(content)
            let images = contents.filter { $0["msgtype"] as? String == "m.image" }
            guard images.count == 2 else { return false }
            // /messages?dir=b returns the second image first.
            XCTAssertEqual(images.last?["body"] as? String, caption)
            XCTAssertNotEqual(images.first?["body"] as? String, caption)
            XCTAssertFalse(contents.contains { $0["msgtype"] as? String == "m.text" && $0["body"] as? String == caption })
            for image in images {
                let info = image["info"] as? [String: Any]
                XCTAssertEqual(info?["w"] as? Int, 1200)
                XCTAssertEqual(info?["h"] as? Int, 900)
                XCTAssertEqual(info?["mimetype"] as? String, "image/jpeg")
                let relation = image["m.relates_to"] as? [String: Any]
                XCTAssertEqual((relation?["m.in_reply_to"] as? [String: Any])?["event_id"] as? String, original)
                XCTAssertNil(relation?["rel_type"])
            }
            return true
        }

        // Swiped down, it goes; touched beside, too. Nothing is added then.
        openPanel("the panel, again")
        XCTAssertFalse(app.buttons["attach-add"].exists, "nothing chosen in a new panel")
        swipeDown(panel)
        XCTAssertTrue(panel.waitForNonExistence(timeout: 10), "the panel swiped away")
        openPanel("the panel, once more")
        app.windows.firstMatch.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.12)).tap()
        XCTAssertTrue(panel.waitForNonExistence(timeout: 10), "the panel gone, touched beside")
        XCTAssertFalse(element("picked").exists, "nothing laid ready")
    }

    /// Each button does what its item in the menu did: the camera (and its tile in the row)
    /// takes a photo, Video records one, Gallery is iOS's picker, File iOS's files, Poll and
    /// Location their forms, Formatting the bar (lit while it is up). Replies offer the same
    /// choices, and edits only formatting. The camera is a stand-in on the simulator.
    func testEachButtonDoesWhatItsMenuItemDid() async throws {
        _ = try await conversation("wim", with: "xan", "what will you send?", arguments: ["--camera-stand-in"])
        openPanel(answering: "allow", picture: "buttons-asked-full")
        let panel = element("attach-panel")

        // Camera, and the camera's tile: a photo, laid ready by a name of its own.
        for (id, what) in [("attach-photo", "Camera"), ("recent-camera", "the camera's tile")] {
            if !panel.exists { openPanel("the panel, for \(what)") }
            element(id).tap()
            XCTAssertTrue(panel.waitForNonExistence(timeout: 10), "\(what): the panel gone")
            XCTAssertTrue(element("picked").waitForExistence(timeout: 30), "\(what): the photo, ready above the box")
            XCTAssertTrue(showing("photo-").exists, "\(what): by a name of its own")
            app.buttons["send"].tap()
            XCTAssertTrue(element("picked").waitForNonExistence(timeout: 30), "\(what): sent")
        }

        // Video: a video, the same way.
        openPanel("the panel, for Video")
        element("attach-video").tap()
        XCTAssertTrue(element("picked").waitForExistence(timeout: 60), "the video, ready above the box")
        XCTAssertTrue(showing("video-").exists, "by a name of its own")
        app.buttons["send"].tap()
        XCTAssertTrue(element("picked").waitForNonExistence(timeout: 30), "the video, sent")

        // Gallery: iOS's picker of photos and videos.
        openPanel("the panel, for Gallery")
        element("attach-pictures").tap()
        let photo = app.images.matching(identifier: "PXGGridLayout-Info").firstMatch
        XCTAssertTrue(photo.waitForExistence(timeout: 30), "iOS's picker")
        shot("buttons-gallery")
        cancel("iOS's picker", until: photo)

        // File: iOS's files.
        openPanel("the panel, for File")
        element("attach-file").tap()
        let files = app.navigationBars.matching(NSPredicate(format: "identifier IN {'Recents', 'Browse', 'On My iPhone'}")).firstMatch
        let browsing = app.descendants(matching: .any).matching(NSPredicate(format: "label IN {'Recents', 'Browse', 'Shared'}")).firstMatch
        try await eventually("iOS's files") { files.exists || browsing.exists }
        shot("buttons-file")
        cancel("iOS's files", until: browsing)

        // Poll: its form.
        openPanel("the panel, for Poll")
        element("attach-poll").tap()
        let ask = app.buttons["poll-ask"]
        XCTAssertTrue(ask.waitForExistence(timeout: 10), "the poll's form")
        cancel("the poll's form", until: ask)

        // Location: its sheet with the map (iOS asks once whether the app may know where).
        openPanel("the panel, for Location")
        element("attach-location").tap()
        XCTAssertTrue(element("map").waitForExistence(timeout: 30), "the map")
        let allowWhere = springboard.buttons["Allow While Using App"]
        if allowWhere.waitForExistence(timeout: 5) {
            allowWhere.tap()
            _ = allowWhere.waitForNonExistence(timeout: 10)
        }
        cancel("the place's sheet", until: element("map"))

        // Formatting: the bar, and its button lit while it is up; touched again, the bar goes.
        openPanel("the panel, for Formatting")
        XCTAssertFalse(element("attach-formatting").isSelected, "not lit while the bar is away")
        element("attach-formatting").tap()
        XCTAssertTrue(element("format-bar").waitForExistence(timeout: 10), "the formatting bar")
        openPanel("the panel, with the bar up")
        XCTAssertTrue(element("attach-formatting").isSelected, "lit while the bar is up")
        shot("buttons-formatting-lit")
        element("attach-formatting").tap()
        XCTAssertTrue(element("format-bar").waitForNonExistence(timeout: 10), "the bar gone")

        // A reply keeps its target when the gallery is cancelled.
        let composer = element("composer")
        composer.tap()
        composer.typeText("all sent")
        app.buttons["send"].tap()
        let sent = message("all sent")
        XCTAssertTrue(sent.waitForExistence(timeout: 30), "the words sent")
        press(sent, until: element("action-reply"), "what can be done with the message")
        element("action-reply").tap()
        XCTAssertTrue(element("drafting").waitForExistence(timeout: 10), "answering")
        openPanel("the panel, while answering")
        XCTAssertTrue(element("attach-formatting").exists, "Formatting")
        for id in ["attach-pictures", "attach-photo", "attach-video", "attach-file", "attach-poll", "attach-location", "recent-camera"] {
            XCTAssertTrue(element(id).exists, "\(id) with an answer")
        }
        shot("buttons-answering")
        element("attach-pictures").tap()
        XCTAssertTrue(photo.waitForExistence(timeout: 30))
        // The reply itself also has a Cancel button behind the system picker.
        app.buttons.matching(NSPredicate(format: "identifier == 'Cancel'")).firstMatch.tap()
        XCTAssertTrue(photo.waitForNonExistence(timeout: 15))
        XCTAssertTrue(element("drafting").label.contains("all sent"))
        XCTAssertFalse(app.buttons["send"].isEnabled)

        press(sent, until: element("action-edit"), "edit the message instead")
        element("action-edit").tap()
        openPanel("the panel, while editing")
        XCTAssertTrue(element("attach-formatting").exists)
        XCTAssertFalse(element("attach-pictures").exists)
        XCTAssertFalse(element("recent-camera").exists)
    }

    /// Where the photos are not allowed, a tile in their place says so; touched, it opens the
    /// app's settings, as iOS asks no more. The buttons are there as ever.
    func testDeniedPhotosLeaveATileThatOpensTheSettings() async throws {
        let (_, room, _) = try await conversation("yan", with: "zia", "send me a picture")
        openPanel(answering: "deny", picture: "denied-asked")
        let tile = element("photos-allow")
        XCTAssertTrue(tile.waitForExistence(timeout: 10), "the tile in the photos' place")
        XCTAssertEqual(tile.label, "Show recent photos here")
        XCTAssertFalse(app.buttons.matching(identifier: "recent-photo").firstMatch.exists, "no photos")
        XCTAssertTrue(element("recent-camera").exists, "the camera's tile beside it")
        XCTAssertTrue(element("attach-pictures").exists, "Gallery as ever")
        XCTAssertGreaterThan(tile.frame.width, element("recent-camera").frame.width * 2, "the rest of the row")
        shot("attach-denied")
        tile.tap()
        let settings = XCUIApplication(bundleIdentifier: "com.apple.Preferences")
        XCTAssertTrue(settings.wait(for: .runningForeground, timeout: 20), "the settings")
        shot("denied-settings")
        let photoSettings = settings.staticTexts.matching(identifier: "Photos").firstMatch
        if photoSettings.waitForExistence(timeout: 3) {
            photoSettings.tap()
        } else {
            // Some simulator versions open Settings at its top-level page.
            Phone.settingsPage(["Privacy & Security", "Photos", "Smaltino"])
        }
        let full = settings.staticTexts.matching(identifier: "Full Access").firstMatch
        guard full.waitForExistence(timeout: 15) else {
            keepTree("settings-photo-access", of: settings)
            return XCTFail("the full-access option in Settings")
        }
        full.tap()
        let confirmAccess = [settings, springboard].map {
            $0.alerts.buttons.matching(NSPredicate(format: "label IN {'Allow Full Access', 'Allow', 'Full Access'}")).firstMatch
        }
        if let allow = firstThere(confirmAccess, seconds: 3) { allow.tap() }
        let fullRow = settings.cells.containing(.staticText, identifier: "Full Access").firstMatch
        XCTAssertTrue(fullRow.isSelected, "iOS granted full access")
        // iOS may restart an app when its access changes. If it kept the app in the
        // background, the very same sheet must reflect the change as soon as it returns.
        if app.state == .notRunning {
            app.launchArguments.removeAll { $0 == "--forget-everything" }
            app.launch()
            try await backIn(room)
            openPanel()
        } else {
            app.activate()
        }
        let photos = app.buttons.matching(identifier: "recent-photo").firstMatch
        try await eventually("photos allowed when returning from Settings", seconds: 30) {
            element("attach-panel").exists && !tile.exists && photos.exists
        }
    }

    /// Where only some photos are allowed, those show, after a tile that has iOS show which
    /// to choose more of.
    func testSomePhotosAllowedShowWithATileToChooseMore() async throws {
        let (_, room, _) = try await conversation("abe", with: "bo", "only some of them", arguments: [])
        // Meadow and Pond (2025) were imported by simctl, independently of this app.
        // PhotoKit always lets an app read photos it created itself, including with limited access.
        openPanel(answering: "limited", picture: "limited-asked")
        let ours = NSPredicate(format: "label CONTAINS '2025' AND label BEGINSWITH 'Photo,'")
        guard let chosen = inSight(ours) else {
            keepTree("limited-chooser-app", of: app)
            keepTree("limited-chooser-springboard", of: springboard)
            shot("limited-chooser-missing")
            return XCTFail("ours, in iOS's sheet to choose from")
        }
        shot("limited-chooser")
        // iOS's sheet does not show what was chosen before the same way each time. A first
        // answer's came with nothing chosen, or, after the photos were taken back, with Meadow
        // and Pond chosen as a run before had left them ("Show Selected (2)", 21 December
        // 2026); the one to choose more came with Meadow chosen, or once with nothing, so that
        // Pond alone was then allowed (20 December). What it shows is iOS's; that the tile
        // opens it and the row shows what is allowed after, is the app's. So each sheet is
        // left with what the test means chosen: Meadow alone here, both of them further on.
        let pond = NSPredicate(format: "label CONTAINS '2025' AND label BEGINSWITH 'Live Photo,'")
        have(chosen, chosen: true, "Meadow selected in the system photo picker")
        if let other = inSight(pond, seconds: 5) { have(other, chosen: false, "Pond not selected in the system photo picker") }
        let done = [app!, springboard].map {
            $0.buttons.matching(NSPredicate(format: "label IN {'Done', 'Continue', 'Allow', 'Add'}")).firstMatch
        }
        guard let confirm = firstThere(done, seconds: 10) else {
            keepTree("limited-confirm-app", of: app)
            keepTree("limited-confirm-springboard", of: springboard)
            return XCTFail("the chooser's button to confirm the photo")
        }
        confirm.tap()

        // Those allowed in the row, after the camera's tile and the one to choose more.
        let more = element("photos-more")
        XCTAssertTrue(more.waitForExistence(timeout: 20), "the tile to choose more")
        XCTAssertEqual(more.label, "Choose more")
        let imported = app.buttons.matching(NSPredicate(format: "identifier == 'recent-photo' AND value CONTAINS '2025'"))
        if !imported.firstMatch.waitForExistence(timeout: 10) || imported.count != 1 {
            keepTree("limited-result-tree", of: app)
            shot("limited-result")
            return XCTFail("one 2025 photo should be available after the selection; found \(imported.count)")
        }
        XCTAssertLessThan(element("recent-camera").frame.minX, more.frame.minX, "the camera's tile first")
        XCTAssertLessThan(more.frame.minX, imported.element(boundBy: 0).frame.minX, "then the way to choose more")
        shot("attach-limited")

        // Add Pond using the same open sheet; both newly permitted photos should appear.
        more.tap()
        guard let second = inSight(pond) else { return XCTFail("Pond in the system photo picker") }
        shot("limited-choose-more")
        if let meadow = inSight(ours, seconds: 5) { have(meadow, chosen: true, "Meadow still selected in the system photo picker") }
        have(second, chosen: true, "Pond selected")
        guard let update = firstThere(done, seconds: 10) else { return XCTFail("the chooser's button to confirm both photos") }
        update.tap()
        try await eventually("both imported photos available after choosing more") { more.exists && imported.count == 2 }
        try await allowAllAgain(room)
    }

    /// A photo just taken with the camera is offered just above the box (JustTaken.swift), once
    /// all the photos are allowed, as the app comes back to the front: small, with what it is,
    /// and a way to wave it away. Touched, it lies ready as one chosen in the panel does, and is
    /// not sent; the conversation opened again does not offer it a second time. As
    /// RecentPhotosTest has it on Android. The photo is the app's own, of now
    /// (`--test-just-taken`), taken out of the library again after the test.
    func testAPhotoJustTakenIsOfferedAboveTheBoxOnce() async throws {
        let (_, room, _) = try await conversation("cai", with: "dee", "take a picture", arguments: ["--test-just-taken"])
        addTeardownBlock { MainActor.assumeIsolated { self.takeOutJustTaken() } }
        let chip = element("just-taken")
        try await never("a photo just taken offered, the photos not allowed yet") { chip.exists }

        openPanel(answering: "allow", picture: "just-taken-asked")
        let panel = element("attach-panel")
        swipeDown(panel)
        XCTAssertTrue(panel.waitForNonExistence(timeout: 10), "the panel put away")
        // Out of sight and back, as from the camera.
        XCUIDevice.shared.press(.home)
        app.activate()
        XCTAssertTrue(chip.waitForExistence(timeout: 30), "the photo just taken, offered above the box")
        XCTAssertEqual(chip.label, "Photo just taken: add to message")
        XCTAssertEqual(element("just-taken-close").label, "Not this one")
        XCTAssertLessThan(chip.frame.maxY, element("composer").frame.minY + 1, "above the box")
        XCTAssertFalse(element("picked").exists, "nothing laid ready by itself")
        shot("just-taken")

        chip.tap()
        try await eventually("it, ready above the box", seconds: 30) {
            app.descendants(matching: .any).matching(identifier: "picked").count == 1
        }
        XCTAssertTrue(chip.waitForNonExistence(timeout: 10), "the offer gone")
        shot("just-taken-laid")

        // Out of sight and back again, and the conversation opened again: not a second time.
        XCUIDevice.shared.press(.home)
        app.activate()
        // (A touch while iOS is still bringing the app back is lost: two runs in three after
        // the rebase of 21 December 2026 stayed in the conversation. Back again while it is
        // still there, three times at most.)
        let row = app.buttons["room \(room)"]
        for _ in 0..<3 where element("attach").exists && !row.exists {
            back()
            _ = row.waitForExistence(timeout: 8)
        }
        XCTAssertTrue(row.waitForExistence(timeout: 30), "the list")
        tap(row, until: element("attach"), "the conversation again")
        XCTAssertTrue(element("picked").waitForExistence(timeout: 30), "the photo, still ready")
        try await never("the photo offered a second time") { chip.exists }
    }

    /// With only some photos allowed, no photo just taken is offered: iOS shows the app none
    /// taken since. Not even the app's own of now, which it may see.
    func testWithSomePhotosAllowedNoPhotoJustTakenIsOffered() async throws {
        let (_, room, _) = try await conversation("eli", with: "fay", "only some", arguments: ["--test-just-taken"])
        addTeardownBlock { MainActor.assumeIsolated { self.takeOutJustTaken() } }
        openPanel(answering: "limited", picture: "just-taken-limited-asked")
        guard let chosen = inSight(NSPredicate(format: "label CONTAINS '2025' AND label BEGINSWITH 'Photo,'")) else {
            keepTree("just-taken-chooser-app", of: app)
            keepTree("just-taken-chooser-springboard", of: springboard)
            return XCTFail("ours, in iOS's sheet to choose from")
        }
        have(chosen, chosen: true, "Meadow selected in the system photo picker")
        let done = [app!, springboard].map {
            $0.buttons.matching(NSPredicate(format: "label IN {'Done', 'Continue', 'Allow', 'Add'}")).firstMatch
        }
        guard let confirm = firstThere(done, seconds: 10) else { return XCTFail("the chooser's button to confirm the photo") }
        confirm.tap()
        XCTAssertTrue(element("photos-more").waitForExistence(timeout: 20), "some photos allowed")
        let panel = element("attach-panel")
        swipeDown(panel)
        XCTAssertTrue(panel.waitForNonExistence(timeout: 10), "the panel put away")
        XCUIDevice.shared.press(.home)
        app.activate()
        try await never("a photo just taken offered, with some photos allowed") { element("just-taken").exists }
        shot("just-taken-limited")
        // (No photo of now again as it starts anew; the test's own goes after it.)
        app.launchArguments.removeAll { $0 == "--test-just-taken" }
        try await allowAllAgain(room)
    }

    /// That `seen` does not come true in some seconds: what is looked for as the conversation
    /// opens or comes to the front has had its time.
    private func never(_ what: String, seconds: Double = 6, _ seen: () -> Bool) async throws {
        let until = Date().addingTimeInterval(seconds)
        while Date() < until {
            if seen() { return XCTFail(what) }
            try await Task.sleep(for: .milliseconds(500))
        }
    }

    /// The photos the app put in the library as just taken, taken out again as it starts anew
    /// (`--test-just-taken-gone`), iOS asking first: a photo of now would be the newest for
    /// the tests after this one, which take one of the simulator's own to be.
    private func takeOutJustTaken() {
        app.terminate()
        app.launchArguments = app.launchArguments.filter { !["--forget-everything", "--test-just-taken"].contains($0) }
        if !app.launchArguments.contains("--test-just-taken-gone") { app.launchArguments.append("--test-just-taken-gone") }
        app.launch()
        let delete = [app!, springboard].map { $0.buttons["Delete"] }
        guard let button = firstThere(delete, seconds: 20) else {
            keepTree("just-taken-gone-app", of: app)
            keepTree("just-taken-gone-springboard", of: springboard)
            return
        }
        shot("just-taken-gone-asked")
        button.tap()
        _ = button.waitForNonExistence(timeout: 10)
    }

    /// How it looks, in light, dark and black: on the sheet's ground (black's pure black), the
    /// buttons' circles on the tonal colour, which differs from it; one of ours chosen, and
    /// drawn up. Pictures: attach-look-LOOK, attach-look-grid-LOOK.
    func testThePanelLooksInLightDarkAndBlack() async throws {
        let (_, room, _) = try await conversation("cy", with: "di", "show the glazes")
        openPanel(answering: "allow", picture: "look-asked-full")
        try await eventually("our photos, in the library") { ourPhotos.count == 2 }
        swipeDown(element("attach-panel"))
        XCTAssertTrue(element("attach-panel").waitForNonExistence(timeout: 10), "the panel gone")
        for look in ["light", "dark", "black"] {
            startAgain(in: look)
            tap(app.buttons["room \(room)"], until: element("attach"), "\(look): the conversation")
            openPanel("\(look): the panel")
            try await eventually("\(look): our photos") { ourPhotos.count == 2 }
            ourPhotos.element(boundBy: 0).tap()
            XCTAssertTrue(element("attach-add").waitForExistence(timeout: 10), "\(look): one chosen")
            settle()
            shot("attach-look-\(look)")
            // (Its words in the theme's ink: iOS's white was 1.7:1 on the dark theme's accent.)
            let words = AuditScene(app, XCUIScreen.main.screenshot()).buttonLabelContrast(in: element("attach-add").frame)
            XCTAssertGreaterThanOrEqual(words ?? 0, 4.5, "\(look): \"Add 1\", readable")
            // The ground beside the buttons, and a button's circle beside its drawing.
            let gallery = element("attach-pictures").frame
            let ground = pixel(at: CGPoint(x: gallery.minX - 8, y: gallery.minY + 28))
            let circle = pixel(at: CGPoint(x: gallery.midX - 20, y: gallery.minY + 28))
            note("\(look): ground \(String(describing: ground)), circle \(String(describing: circle))")
            if let ground, let circle {
                XCTAssertTrue(circle.differs(ground), "\(look): the circle on the ground: \(circle) on \(ground)")
                switch look {
                case "black": XCTAssertTrue(ground.red + ground.green + ground.blue < 24, "black: pure black: \(ground)")
                case "dark": XCTAssertFalse(ground.red + ground.green + ground.blue > 300, "dark: dark: \(ground)")
                default: XCTAssertTrue(ground.red + ground.green + ground.blue > 600, "light: light: \(ground)")
                }
            }
            drawUp(element("attach-panel"))
            XCTAssertTrue(element("recent-grid").waitForExistence(timeout: 10), "\(look): the grid")
            settle()
            shot("attach-look-grid-\(look)")
            swipeDown(element("attach-panel"))
            if element("attach-panel").waitForExistence(timeout: 2) { swipeDown(element("attach-panel")) }
            XCTAssertTrue(element("attach-panel").waitForNonExistence(timeout: 10), "\(look): the panel gone")
        }
    }

    /// At the accessibility sizes of text (AX4, AX5) every button is within reach: the panel
    /// within the screen, its Add whole there, and the last of the round buttons, Formatting,
    /// brought into sight (the panel drawn up, and the buttons dragged), over that Add, and
    /// touched; from the panel's usual height and drawn up, with the photos not allowed, and
    /// allowed (drawn up, half a row of the grid in sight at least, with one of them chosen
    /// and with none).
    /// Telling on a small iPhone above all, where drawn up at those sizes the grid, the buttons
    /// and Add need more than the panel's height (AttachPanel.swift, `DrawnUp`):
    /// `SMALTINO_IOS_DEVICE="iPhone SE (3rd generation)" scripts/ios.sh test` with this test.
    /// Pictures: reach-SIZE-…, and reach-SIZE-…-last with Formatting in sight.
    func testAtTheAccessibilitySizesEveryButtonIsInReach() async throws {
        // (Every case pictured, even where one before it was not as it should be.)
        continueAfterFailure = true
        let (_, room, _) = try await conversation("eli", with: "fay", "anything to add")
        let sizes = [("ax4", "UICTContentSizeCategoryAccessibilityXXL"), ("ax5", "UICTContentSizeCategoryAccessibilityXXXL")]
        // The photos not allowed: the tile in their place.
        openPanel(answering: "deny", picture: "reach-denied-asked")
        XCTAssertTrue(element("photos-allow").waitForExistence(timeout: 10), "the tile in the photos' place")
        swipeDown(element("attach-panel"))
        XCTAssertTrue(element("attach-panel").waitForNonExistence(timeout: 10), "the panel gone")
        for (size, category) in sizes {
            try await startAgain(at: category, in: room)
            reachTheLast("\(size)-denied", denied: true)
            reachTheLast("\(size)-denied-drawn-up", drawnUp: true, denied: true)
        }
        // All of them allowed again, iOS asking at the panel; the panel kept open until ours
        // are in the library. (Started again while the app put them there, it put them there
        // again: three times, and the tests after this one, which count them, failed.)
        app.resetAuthorizationStatus(for: .photos)
        app.launch()
        try await backIn(room)
        openPanel(answering: "allow", picture: "reach-allowed")
        try await eventually("our photos and our video, in the library", seconds: 60) { ourPhotos.count >= 2 && ourVideo.exists }
        swipeDown(element("attach-panel"))
        XCTAssertTrue(element("attach-panel").waitForNonExistence(timeout: 10), "the panel gone")
        for (size, category) in sizes {
            try await startAgain(at: category, in: room)
            reachTheLast(size)
            reachTheLast("\(size)-drawn-up", drawnUp: true)
            reachTheLast("\(size)-drawn-up-chosen", drawnUp: true, choosing: true)
        }
    }

    /// The app started again with its text at `category` (as Settings, Larger Text, names
    /// it), in the conversation of `room`.
    private func startAgain(at category: String, in room: String) async throws {
        app.terminate()
        let size = "-UIPreferredContentSizeCategoryName"
        app.launchArguments = app.launchArguments.filter {
            $0 != "--forget-everything" && $0 != size && !$0.hasPrefix("UICTContentSizeCategory")
        } + [size, category]
        app.launch()
        try await backIn(room)
    }

    /// The two-second clip has a plain, dark picture. In "0:02" the 2 reaches the
    /// top of the other digits. At AX5 we saw "0:…" with just dots at the foot.
    private func videoLength(in grid: XCUIElement, _ name: String) {
        let video = ourVideo
        guard video.exists else { return note("\(name): video outside the visible grid") }
        XCTAssertEqual(video.label, "Video, 0:02")
        let tile = video.frame
        // A short grid can show only the tops of the tiles. Measure where the
        // lower half is visible, clear of the white selection ring and corners.
        let foot = CGRect(x: tile.minX + 6, y: tile.midY, width: tile.width - 12, height: tile.height / 2 - 6)
        guard !foot.isEmpty, grid.frame.contains(foot) else { return note("\(name): video foot outside the grid: \(tile)") }
        let white = Colour(red: 255, green: 255, blue: 255)
        guard let digits = box(of: white, in: foot) else { return XCTFail("\(name): the video's time missing") }
        let last = CGRect(x: digits.maxX - digits.width / 4, y: digits.minY, width: digits.width / 4, height: digits.height / 2)
        note("\(name): video \(tile), duration \(digits), last digit \(last)")
        XCTAssertTrue(anyPixel(in: last) { white.near($0) }, "\(name): the final 2 of 0:02 in sight")
    }

    /// The button said the whole label to VoiceOver even when only “Sho…” was drawn.
    /// The camera tile beside it stays square and scales with the sheet at either height.
    private func photoPermission(_ name: String, in panel: XCUIElement, drawnUp: Bool) {
        let button = app.buttons["photos-allow"]
        guard button.waitForExistence(timeout: 10), button.isHittable else { return XCTFail("\(name): the permission button") }
        XCTAssertEqual(button.label, "Show recent photos here")
        let tile = button.frame
        let camera = element("recent-camera").frame
        note("\(name): photos-allow \(tile), camera \(camera)")
        XCTAssertGreaterThan(camera.height, 0)
        XCTAssertGreaterThanOrEqual(tile.height, camera.height - 1)
        guard UIDevice.current.userInterfaceIdiom == .phone else { return }
        XCTAssertGreaterThan(tile.height, camera.height + 1, "\(name): room to wrap beside the camera")
        // On a short screen the foot may only be visible once the panel is drawn up.
        guard panel.frame.insetBy(dx: -1, dy: -1).contains(tile) else {
            XCTAssertFalse(drawnUp, "\(name): the whole permission tile in the drawn-up panel")
            return
        }
        let dark = pixel(at: CGPoint(x: tile.minX + 6, y: tile.midY))?.dark == true
        let ink = dark ? 0xE2 : 0x1B
        guard let words = box(of: Colour(red: ink, green: ink, blue: ink), in: tile.insetBy(dx: 4, dy: 4)) else {
            return XCTFail("\(name): missing permission label")
        }
        note("\(name): photos-allow words \(words)")
        XCTAssertLessThan(words.minX - tile.minX, camera.width / 2, "\(name): the words use the tile's width")
        XCTAssertGreaterThan(words.height, camera.height / 2, "\(name): more than one line of ink")
    }

    /// Opens the panel (drawn up, `drawnUp`; a photo chosen first, `choosing`), brings its last
    /// button into sight by dragging over the buttons as a thumb does, and touches it: the
    /// panel goes. Pictures: reach-NAME, reach-NAME-last.
    private func reachTheLast(_ name: String, drawnUp: Bool = false, choosing: Bool = false, denied: Bool = false) {
        let panel = element("attach-panel")
        let last = element("attach-formatting")
        let add = element("attach-add")
        let grid = element("recent-grid")
        let window = app.windows.firstMatch.frame
        openPanel("\(name): the panel")
        XCTAssertTrue(last.waitForExistence(timeout: 10), "\(name): Formatting")
        if choosing {
            let photo = app.buttons.matching(identifier: "recent-photo").firstMatch
            XCTAssertTrue(photo.waitForExistence(timeout: 20), "\(name): a photo")
            photo.tap()
            XCTAssertTrue(add.waitForExistence(timeout: 10), "\(name): one chosen")
        }
        if drawnUp {
            drawUp(panel)
            if element("recent-photo").exists { XCTAssertTrue(grid.waitForExistence(timeout: 10), "\(name): the grid") }
        }
        // (At rest: a drag on a sheet still coming up was taken for a touch of File, once.)
        settle()
        if panel.exists { still(panel) }
        shot("reach-\(name)")
        if denied { photoPermission(name, in: panel, drawnUp: drawnUp) }
        if drawnUp && !choosing && grid.exists { videoLength(in: grid, name) }
        let ids = ["attach-pictures", "attach-photo", "attach-video", "attach-file", "attach-poll", "attach-location", "attach-formatting"]
        let frames = ids.map { element($0).frame }
        note("\(name): window \(window), panel \(panel.frame), grid \(grid.exists ? "\(grid.frame)" : "none"), "
            + "add \(add.exists ? "\(add.frame)" : "none"), buttons \(frames)")
        if drawnUp {
            XCTAssertTrue(panel.frame.minY >= window.minY - 1 && panel.frame.maxY <= window.maxY + 1,
                          "\(name): the panel within the screen: \(panel.frame), \(window)")
        }
        if choosing {
            XCTAssertTrue(add.frame.maxY <= window.maxY + 1 && add.isHittable, "\(name): Add whole on the screen: \(add.frame), \(window)")
        }
        // In sight: within the window, under the grid and over Add where they are, and touchable.
        func inSight() -> Bool {
            guard last.waitForExistence(timeout: 5) else { return false }
            let at = last.frame
            let foot = add.exists ? add.frame.minY : window.maxY
            let top = grid.exists ? grid.frame.maxY : window.minY
            return last.isHittable && at.minY >= top - 1 && at.maxY <= foot + 1
        }
        for _ in 0..<6 where last.exists && !inSight() {
            if panel.frame.minY > window.height / 4 {
                // At its usual height, drawn up from its top edge. (A drag over the buttons drew
                // the sheet up under the finger, and the button there, which moved with it,
                // took it for a touch now and then: File, whose picker came instead.)
                drawUp(panel)
            } else {
                // Drawn up, from over the lowest buttons in sight, between two of them, clear of
                // the edge iOS keeps for itself.
                let foot = (add.exists ? add.frame.minY : window.maxY) - 60
                let from = app.coordinate(withNormalizedOffset: .zero).withOffset(CGVector(dx: window.midX, dy: foot))
                from.press(forDuration: 0.05, thenDragTo: app.coordinate(withNormalizedOffset: .zero).withOffset(CGVector(dx: window.midX, dy: foot - 200)),
                           withVelocity: .slow, thenHoldForDuration: 0.3)
            }
            settle()
            if panel.exists { still(panel) }
        }
        shot("reach-\(name)-last")
        guard last.exists else {
            keepTree("reach-\(name)-gone", of: app)
            return XCTFail("\(name): Formatting gone after a drag (taken for a touch?)")
        }
        let reached = inSight()
        note("\(name): Formatting \(last.frame), in sight \(reached); panel \(panel.frame), grid \(grid.exists ? "\(grid.frame)" : "none"), "
            + "add \(add.exists ? "\(add.frame)" : "none")")
        XCTAssertTrue(reached, "\(name): Formatting in sight, within the panel: \(last.frame), \(window)")
        if drawnUp && grid.exists {
            XCTAssertGreaterThanOrEqual(grid.frame.height, 47, "\(name): half a row of the grid in sight at least: \(grid.frame)")
        }
        if reached {
            last.tap()
            XCTAssertTrue(panel.waitForNonExistence(timeout: 10), "\(name): the panel gone at Formatting")
        }
        // (Else put away from its top edge, or the window's where it reaches over that.)
        for _ in 0..<3 where panel.exists {
            let top = max(panel.frame.minY, window.minY + 40) + 8
            app.coordinate(withNormalizedOffset: .zero).withOffset(CGVector(dx: window.midX, dy: top))
                .press(forDuration: 0.1, thenDragTo: app.windows.firstMatch.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.98)),
                       withVelocity: .fast, thenHoldForDuration: 0)
            _ = panel.waitForNonExistence(timeout: 5)
        }
        XCTAssertFalse(panel.exists, "\(name): the panel put away")
    }

    /// Something that comes up over the app put away: its Cancel or Close where it has one,
    /// else swiped down; `until` gone then.
    private func cancel(_ what: String, until gone: XCUIElement) {
        let ways = app.buttons.matching(NSPredicate(format: "label IN {'Cancel', 'Close'} OR identifier IN {'Cancel', 'Close'}"))
        if ways.firstMatch.waitForExistence(timeout: 5) {
            ways.firstMatch.tap()
        } else {
            app.swipeDown(velocity: .fast)
        }
        if !gone.waitForNonExistence(timeout: 15) {
            keepTree("cancel-\(what)", of: app)
            XCTFail("\(what): gone")
        }
    }

    /// Leaves `photo` in iOS's sheet chosen or not, as `chosen` says, whichever it showed:
    /// touched only where it does not show so within a moment (in which the sheet may still
    /// be marking what it has chosen), and once more where a touch did not take.
    private func have(_ photo: XCUIElement, chosen: Bool, _ what: String) {
        if shows(photo, chosen: chosen, seconds: 1.5) { return }
        photo.tap()
        if shows(photo, chosen: chosen, seconds: 3) { return }
        photo.tap()
        XCTAssertTrue(shows(photo, chosen: chosen, seconds: 3), what)
    }

    /// Whether `element` shows chosen, or not, as `chosen` says, within `seconds`.
    private func shows(_ element: XCUIElement, chosen: Bool, seconds: TimeInterval) -> Bool {
        let until = Date().addingTimeInterval(seconds)
        while element.isSelected != chosen {
            if Date() >= until { return false }
            Thread.sleep(forTimeInterval: 0.3)
        }
        return true
    }

    /// The first photo that `predicate` finds in iOS's sheet to choose photos from (the app's
    /// or SpringBoard's) that is in sight there, within `seconds`: whole on the screen, above
    /// the sheet's buttons at its foot; where it is there only further down, the sheet's photos
    /// are drawn up a little, three times at most, until it is. A photo touched where those
    /// buttons stand, or further down, is not chosen: in the nightly run of 22 December 2026
    /// the photo just taken, first, and ours four times over (scripts/ios.sh had put them in
    /// the simulators again each time its marks were cleared away) had pushed every Meadow
    /// down to the sheet's foot, and two touches on the first chose nothing, on both servers.
    private func inSight(_ predicate: NSPredicate, seconds: TimeInterval = 30) -> XCUIElement? {
        let screen = springboard.frame
        let foot = screen.maxY - 110
        let until = Date().addingTimeInterval(seconds)
        var drawn = 0
        repeat {
            for one in [app!, springboard] {
                let found = one.images.matching(predicate).allElementsBoundByIndex
                if let seen = found.first(where: { !$0.frame.isEmpty && $0.frame.minY >= screen.minY && $0.frame.maxY <= foot }) {
                    if found.count > 1 || drawn > 0 {
                        note("\(found.count) found, drawn up \(drawn) times, the first at \(found[0].frame), the one taken at \(seen.frame)")
                    }
                    return seen
                }
                if drawn < 3, found.contains(where: { !$0.frame.isEmpty && $0.frame.maxY > foot }) {
                    // Slowly, and held at its end, so that the photos stop where they are let go.
                    let from = springboard.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0))
                    from.withOffset(CGVector(dx: 0, dy: foot - 60))
                        .press(forDuration: 0.1, thenDragTo: from.withOffset(CGVector(dx: 0, dy: foot - 300)),
                               withVelocity: .slow, thenHoldForDuration: 0.3)
                    drawn += 1
                    break
                }
            }
            Thread.sleep(forTimeInterval: 0.5)
        } while Date() < until
        return nil
    }

    /// The first of `elements` that is there, within `seconds`.
    private func firstThere(_ elements: [XCUIElement], seconds: TimeInterval = 30) -> XCUIElement? {
        let until = Date().addingTimeInterval(seconds)
        repeat {
            if let there = elements.first(where: { $0.exists }) { return there }
            Thread.sleep(forTimeInterval: 0.5)
        } while Date() < until
        return nil
    }

    /// For a failure that a picture does not explain: the screen's elements, as a file beside
    /// the pictures.
    private func keepTree(_ name: String, of other: XCUIApplication) {
        guard let folder = ProcessInfo.processInfo.environment["SMALTINO_SHOTS"], !folder.isEmpty else { return }
        let url = URL(fileURLWithPath: folder, isDirectory: true)
        try? FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
        try? other.debugDescription.write(to: url.appendingPathComponent("\(name).txt"), atomically: true, encoding: .utf8)
    }
}

private func content(_ event: [String: Any]) -> [String: Any] { event["content"] as? [String: Any] ?? [:] }
#endif
