import XCTest

/// What every test of the app does: start it from nothing, sign in through the form, wait,
/// and keep pictures of the screen.
@MainActor
class AppTest: XCTestCase {
    var app: XCUIApplication!

    override func setUp() async throws {
        continueAfterFailure = false
        // Only tests reviewed for device privacy (Phone.cleared) can run on a physical device.
        try Phone.mayRun(self)
        // Names of this test's own, at the lab server.
        Lab.run = Lab.fresh()
        app = XCUIApplication()
        // Start with an empty account store and mute the simulator's audio output.
        app.launchArguments = ["--forget-everything", "--mute"]
        // And without iOS's offer to keep a password, whose sheet comes when it likes and
        // takes every touch until it is answered (`PasswordOffer` in Fields.swift). In the
        // environment, which a test's own launch arguments leave as it is.
        app.launchEnvironment["SMALTINO_PASSWORD_OFFER"] = "off"
        // On a real iPhone (Phone.swift): awake, the screen kept on while the app is in
        // front, and the lab reached over the network, iOS's question answered.
        if Phone.here {
            app.launchArguments.append("--stay-awake")
            Phone.wake()
            if let lab = try? Lab() { await Phone.reach(lab.url) }
        }
    }

    /// On a real iPhone a failure keeps nothing XCTest attaches to it of what was on the
    /// screen (the apps' element trees, springboard's with other apps' notifications among
    /// them; pictures). See docs/IOS-DEVICE.md for privacy requirements. What failed
    /// is still said.
    nonisolated override func record(_ issue: XCTIssue) {
        guard Phone.onIt, !issue.attachments.isEmpty else { return super.record(issue) }
        super.record(XCTIssue(type: issue.type, compactDescription: issue.compactDescription,
                              detailedDescription: issue.detailedDescription, sourceCodeContext: issue.sourceCodeContext,
                              associatedError: issue.associatedError, attachments: []))
    }

    /// Starts the app and signs in on its form; the room list is then on screen (iOS's offer
    /// to keep the password, kept away, answered should it come).
    func signIn(_ lab: Lab, _ name: String, _ password: String) {
        app.launch()
        let server = app.textFields["server"]
        XCTAssertTrue(server.waitForExistence(timeout: 30), "the sign-in form")
        server.tap()
        server.typeText(lab.url)
        app.textFields["username"].tap()
        app.textFields["username"].typeText(name)
        app.secureTextFields["password"].tap()
        app.secureTextFields["password"].typeText(password)
        shot("sign-in")
        app.buttons["sign-in"].tap()
        if Phone.here {
            XCTAssertTrue(Phone.signedIn(app), "the room list")
        } else {
            XCTAssertTrue(app.navigationBars.firstMatch.waitForExistence(timeout: 60), "the room list")
        }
        notNowToSavingThePassword()
    }

    /// Opens a folded room-list section once its rooms arrive.
    func expandSection(_ name: String) {
        let heading = element("section-\(name)")
        XCTAssertTrue(heading.waitForExistence(timeout: 60), "the \(name) section")
        if !(heading.value as? String ?? "").isEmpty { heading.tap() }
    }

    /// Chooses a room filter, scrolling its strip when the device is too narrow for all six.
    func chooseRoomFilter(_ name: String) {
        let strip = element("conversation-filters")
        XCTAssertTrue(strip.waitForExistence(timeout: 30))
        let chip = app.buttons["filter-\(name)"]
        let viewport = strip.frame.intersection(app.frame)
        for _ in 0..<3 {
            if chip.exists && !chip.frame.isEmpty {
                let center = CGPoint(x: chip.frame.midX, y: chip.frame.midY)
                if viewport.contains(center) { break }
                if center.x < viewport.minX { strip.swipeRight() } else { strip.swipeLeft() }
            } else if ["All", "Unread", "DMs"].contains(name) {
                strip.swipeRight()
            } else {
                strip.swipeLeft()
            }
        }
        XCTAssertTrue(viewport.contains(CGPoint(x: chip.frame.midX, y: chip.frame.midY)), "the \(name) filter is visible")
        chip.tap()
        let selected = NSPredicate(format: "isSelected == true")
        XCTAssertEqual(XCTWaiter().wait(for: [expectation(for: selected, evaluatedWith: chip)], timeout: 10), .completed)
    }

    /// The list layout is a separate choice in the room list's navigation bar.
    func chooseRoomLayout(_ name: String) {
        let layout = element("room-list-layout")
        XCTAssertTrue(layout.waitForExistence(timeout: 30))
        layout.tap()
        let choice = app.buttons[name]
        XCTAssertTrue(choice.waitForExistence(timeout: 10), name)
        choice.tap()
    }

    /// iOS offers to keep the password in Passwords once the form is gone, in a sheet over
    /// the app that takes every touch until it is answered. It can come a while later (seen
    /// after more than 8 s on Synapse), so `tap(_:until:_:)` looks for it again; this waits
    /// for it up to `seconds`. Where the tests keep iOS from offering it (`setUp`), as all
    /// do, there is nothing to wait for: this looks once, and keeps a picture of the sheet
    /// should it come all the same.
    func notNowToSavingThePassword(seconds: TimeInterval = 8) {
        let keptAway = app.launchEnvironment["SMALTINO_PASSWORD_OFFER"] == "off"
        let places = [app!, XCUIApplication(bundleIdentifier: "com.apple.springboard")]
        let until = Date().addingTimeInterval(keptAway ? 0 : seconds)
        repeat {
            if Phone.here { Phone.allowLocalNetwork() }
            for place in places where place.buttons["Not Now"].exists {
                if keptAway { shot("password-offered-\(type(of: self))-\(Int(Date().timeIntervalSince1970))") }
                place.buttons["Not Now"].tap()
                // A touch while the sheet goes away is lost: the sheet is another app's, and
                // XCTest does not wait for what it is doing.
                _ = place.buttons["Not Now"].waitForNonExistence(timeout: 10)
                Thread.sleep(forTimeInterval: 1)
                return
            }
            Thread.sleep(forTimeInterval: 0.3)
        } while Date() < until
    }

    /// Touches `element` until `then` appears. Right after iOS's password sheet a touch can
    /// be lost (seen on both lab servers, also a second after the sheet was gone): touched
    /// again while `element` is still there, three times at most.
    func tap(_ element: XCUIElement, until then: XCUIElement, _ what: String, timeout: TimeInterval = 60) {
        for _ in 0..<3 where element.exists {
            notNowToSavingThePassword(seconds: 0)
            element.tap()
            if then.waitForExistence(timeout: 8) { return }
        }
        XCTAssertTrue(then.waitForExistence(timeout: timeout), what)
    }

    /// Waits until `element` stands where it stood a moment before. As the app comes back
    /// to the front (`app.activate()`), iOS draws it in out of its icon for half a second;
    /// XCTest reads where a button is from that moving picture, and touched there once the
    /// app stood in place: beside it (a call's way out, by 45 points, one run in three).
    func still(_ element: XCUIElement) {
        var before = element.frame
        for _ in 0..<10 {
            Thread.sleep(forTimeInterval: 0.3)
            let now = element.exists ? element.frame : .zero
            if now == before { return }
            before = now
        }
    }

    /// Asserts that `element` stands where it stood (`place`), to within a tenth of a point:
    /// a layout pass can land a frame on 676.3333333333331 where it stood on
    /// 676.333333333333, which is no move anyone sees.
    func standsStill(_ element: XCUIElement, at place: CGRect, _ what: String,
                     file: StaticString = #filePath, line: UInt = #line) {
        let now = element.frame
        let moved = [now.minX - place.minX, now.minY - place.minY,
                     now.width - place.width, now.height - place.height].map(abs).max() ?? 0
        XCTAssertLessThan(moved, 0.1, "\(what): \(place) became \(now)", file: file, line: line)
    }

    /// Presses `element` long until `then` appears; as `tap(_:until:_:)`, again if iOS's
    /// password sheet took the press.
    func press(_ element: XCUIElement, until then: XCUIElement, _ what: String, timeout: TimeInterval = 30) {
        for _ in 0..<3 where element.exists {
            notNowToSavingThePassword(seconds: 0)
            element.press(forDuration: 1)
            if then.waitForExistence(timeout: 8) { return }
        }
        XCTAssertTrue(then.waitForExistence(timeout: timeout), what)
    }

    /// Something on screen whose words hold `text`.
    func showing(_ text: String) -> XCUIElement {
        app.descendants(matching: .any).matching(NSPredicate(format: "label CONTAINS %@", text)).firstMatch
    }

    /// A message in the open conversation that holds `text` (also in what it quotes).
    func message(_ text: String) -> XCUIElement {
        app.descendants(matching: .any)
            .matching(NSPredicate(format: "identifier == 'message' AND label CONTAINS %@", text))
            .firstMatch
    }

    /// Something on screen by the name the tests know it by.
    func element(_ identifier: String) -> XCUIElement {
        app.descendants(matching: .any).matching(identifier: identifier).firstMatch
    }

    /// Writes `text` in the field the tests know as `field`. iOS's offer to keep the password
    /// is answered first where it stands over the app: the touch went to it and not to the
    /// field, which then had no keyboard to type with (a place's words, under the offer that
    /// came while the map found the device, 2026-11-28).
    func write(_ text: String, in field: String) {
        let box = element(field)
        XCTAssertTrue(box.waitForExistence(timeout: 30), "the field \(field)")
        notNowToSavingThePassword(seconds: 0)
        box.tap()
        box.typeText(text)
    }

    /// The person of that name among those a search for people found, once the server has
    /// answered.
    func found(_ name: String) -> XCUIElement {
        let row = element("pick \(name)")
        XCTAssertTrue(row.waitForExistence(timeout: 30), "\(name), found")
        return row
    }

    /// Asks `check` again until it holds, for up to `seconds`. iOS's offer to keep the
    /// password is answered whenever it is found standing over the app meanwhile: it comes
    /// when it likes (40 seconds after a sign-in, once), dims the screen and takes every
    /// touch, and what a check looks for is then not to be seen (a picture's colour, on
    /// Synapse, 2026-11-22).
    func eventually(_ what: String, seconds: Double = 30, _ check: () async throws -> Bool) async throws {
        let until = Date().addingTimeInterval(seconds)
        while Date() < until {
            if try await check() { return }
            notNowToSavingThePassword(seconds: 0)
            try await Task.sleep(for: .milliseconds(500))
        }
        XCTFail("not within \(Int(seconds)) s: \(what)")
    }

    /// A picture of the screen, kept with the test's results, and as a file in the folder
    /// SMALTINO_SHOTS names, where scripts/ios.sh fetches it from. On a real iPhone only of
    /// smaltino's own screen: none while the app is not in front or something of iOS's
    /// stands over it (another app's notification, the lock screen, the notifications
    /// pulled down), looked at before and after (Phone.onlySmaltino); its name begins with
    /// "app-" there, which is what scripts/ios-device.sh keeps. Says whether it took one.
    @discardableResult
    func shot(_ name: String) -> Bool {
        if Phone.here, !Phone.onlySmaltino(app) { return false }
        let screenshot = XCUIScreen.main.screenshot()
        // (Something that came over the app while the picture was taken is in it.)
        if Phone.here, !Phone.onlySmaltino(app) { return false }
        let attachment = XCTAttachment(screenshot: screenshot)
        attachment.name = Phone.here ? "app-\(name)" : name
        attachment.lifetime = .keepAlways
        add(attachment)
        if let folder = ProcessInfo.processInfo.environment["SMALTINO_SHOTS"], !folder.isEmpty {
            let url = URL(fileURLWithPath: folder, isDirectory: true)
            try? FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
            try? screenshot.pngRepresentation.write(to: url.appendingPathComponent("\(name).png"))
        }
        return true
    }
}
