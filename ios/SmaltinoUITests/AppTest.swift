import XCTest

/// The app as the tests start it: each time with UIKit's watch for a layout that goes round,
/// whatever else a test starts it with. Where one view is laid out a hundred times over in
/// one pass, UIKit says in the app's log what set it going and stops the app, and the test
/// fails there, at once, rather than waiting it out. Such a loop kept the app busy for up to
/// minutes as the room's info opened (RoomsView.swift, `RoomPage`), and nothing failed but
/// the time the tests took.
final class WatchedApp: XCUIApplication {
    static let watching = ["-UIViewLayoutFeedbackLoopDebuggingThreshold", "100"]

    override func launch() {
        if !launchArguments.contains(Self.watching[0]) { launchArguments += Self.watching }
        super.launch()
    }
}

/// What every test of the app does: start it from nothing, sign in through the form, wait,
/// and keep pictures of the screen.
@MainActor
class AppTest: XCTestCase {
    var app: XCUIApplication!

    /// Whether the screens this test keeps pictures of are looked over for accessibility as
    /// well (Audit.swift): in the tests of how the app looks.
    var audited: Bool { false }
    /// What those audits found so far, a line each, and what of it was passed over, with why
    /// (Audit.swift).
    var auditFound: [String] = []
    var auditPassed: [String] = []

    override func setUp() async throws {
        continueAfterFailure = false
        // Only tests reviewed for device privacy (Phone.cleared) can run on a physical device.
        try Phone.mayRun(self)
        // Names of this test's own, at the lab server.
        Lab.run = Lab.fresh()
        // What the audits found, said once the test is over (not in an async `tearDown`:
        // after a failure XCTest waits for that on the main thread, as WideTests says).
        let test = name.trimmingCharacters(in: CharacterSet(charactersIn: "-[]")).replacingOccurrences(of: " ", with: ".")
        addTeardownBlock { MainActor.assumeIsolated { self.auditTheEnd(); self.auditsSaid(test) } }
        app = WatchedApp()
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

    /// What the step after signing in (DeviceCheckView.swift) is to do: nothing, as for the
    /// account's first device, which goes straight to its rooms; show, for the test to go on
    /// with; or be passed without confirming the device, which the rooms go on saying.
    enum DeviceStep { case first, confirm, later, alone }

    /// Starts the app and signs in on its form; the room list is then on screen (iOS's offer
    /// to keep the password, kept away, answered should it come), but for `.confirm`. A picture
    /// of the filled-in form is kept unless `picture` is false (a run on the phone that keeps none).
    func signIn(_ lab: Lab, _ name: String, _ password: String, picture: Bool = true, device: DeviceStep = .first) {
        app.launch()
        let server = app.textFields["server"]
        XCTAssertTrue(server.waitForExistence(timeout: 30), "the sign-in form")
        server.tap()
        server.typeText(lab.url)
        app.textFields["username"].tap()
        app.textFields["username"].typeText(name)
        app.secureTextFields["password"].tap()
        app.secureTextFields["password"].typeText(password)
        if picture { shot("sign-in") }
        app.buttons["sign-in"].tap()
        switch device {
        case .first: break
        case .confirm:
            waitForConfirmation()
            return
        case .later: postponeConfirmation()
        // (Nothing can confirm it: the test says what then shows.)
        case .alone: return
        }
        if Phone.here {
            XCTAssertTrue(Phone.signedIn(app), "the room list")
        } else {
            XCTAssertTrue(app.navigationBars.firstMatch.waitForExistence(timeout: 60), "the room list")
        }
        notNowToSavingThePassword()
    }

    /// Waits for the step after signing in, on a device that is not the account's first.
    func waitForConfirmation() {
        XCTAssertTrue(element("cannot-confirm").waitForExistence(timeout: 60), "the new device is to be confirmed")
        notNowToSavingThePassword()
        XCTAssertTrue(element("device-check-title").exists)
        XCTAssertFalse(app.buttons["account"].exists || app.buttons["start"].exists, "no room list before that")
        XCTAssertFalse(element("reset-identity").exists || element("continue-unconfirmed").exists, "what the step does not offer at once")
    }

    /// Past the step after signing in, without confirming this device: it stays unverified.
    /// (Where the account's first device is signed out, nothing is left to confirm this one with:
    /// once that is known the step goes on at once, with no "Can't confirm?" before it. How
    /// soon it is known differs from one time to the next.)
    func postponeConfirmation() {
        let (help, on) = (element("cannot-confirm"), element("continue-unconfirmed"))
        let step = XCTNSPredicateExpectation(predicate: NSPredicate { _, _ in help.exists || on.exists }, object: nil)
        XCTAssertEqual(XCTWaiter().wait(for: [step], timeout: 60), .completed, "the new device is to be confirmed")
        notNowToSavingThePassword()
        XCTAssertTrue(element("device-check-title").exists)
        XCTAssertFalse(app.buttons["account"].exists || app.buttons["start"].exists, "no room list before that")
        if help.exists {
            if !help.isHittable { reach(help, "the way past the step") }
            tap(help, until: on, "what going on without means")
        }
        tap(on, until: app.buttons["account"], "the room list, without confirming")
    }

    /// Opens a folded room-list section once its rooms arrive. Touched again while it stays
    /// folded, three times at most: a banner that comes over the list at that very moment (to
    /// set up recovery, right after the sign-in) moves the heading from under the touch
    /// (2026-12-24).
    func expandSection(_ name: String) {
        let heading = element("section-\(name)")
        XCTAssertTrue(heading.waitForExistence(timeout: 60), "the \(name) section")
        for _ in 0..<3 where heading.exists && !(heading.value as? String ?? "").isEmpty {
            heading.tap()
            let open = XCTNSPredicateExpectation(predicate: NSPredicate { heading, _ in
                guard let heading = heading as? XCUIElement, heading.exists else { return true }
                return (heading.value as? String ?? "").isEmpty
            }, object: heading)
            if XCTWaiter().wait(for: [open], timeout: 5) == .completed { return }
        }
    }

    func roomFilter(_ name: String) -> XCUIElement {
        app.buttons["conversation-filter-\(name)"]
    }

    /// Whether a chip of the filters' row can be touched where it is. (One wholly past the row's
    /// edge is not asked for a point to touch: XCTest fails the test for want of one.)
    private func chipInReach(_ chip: XCUIElement, in strip: XCUIElement) -> Bool {
        chip.exists && strip.frame.intersection(app.windows.firstMatch.frame).intersects(chip.frame) && chip.isHittable
    }

    /// Draws the row of the filters and the user's own lists sideways until `chip` can be
    /// touched; `earlier`: which way it is, while it is not there at all.
    func reachChip(_ chip: XCUIElement, earlier: Bool = false, _ what: String) {
        let strip = element("conversation-filters")
        XCTAssertTrue(strip.waitForExistence(timeout: 30), "the row of filters")
        for _ in 0..<8 where !chipInReach(chip, in: strip) {
            if chip.exists ? chip.frame.midX < strip.frame.midX : earlier { strip.swipeRight() } else { strip.swipeLeft() }
        }
        XCTAssertTrue(chipInReach(chip, in: strip), what)
    }

    /// The choices are in a horizontal row. At larger sizes only a few fit at once.
    func chooseRoomFilter(_ name: String, selected: Bool = true) {
        let choice = roomFilter(name)
        reachChip(choice, earlier: ["Unread", "DMs", "Rooms"].contains(name), name)
        XCTAssertEqual(choice.label, name)
        choice.tap()
        let changed = NSPredicate(format: selected ? "isSelected == true" : "isSelected == false")
        XCTAssertEqual(XCTWaiter().wait(for: [expectation(for: changed, evaluatedWith: choice)], timeout: 10), .completed, name)
    }

    func clearRoomFilters() {
        let clear = app.buttons["conversation-filter-clear"]
        XCTAssertTrue(clear.waitForExistence(timeout: 10))
        XCTAssertEqual(clear.label, "Clear")
        clear.tap()
        XCTAssertTrue(clear.waitForNonExistence(timeout: 10))
    }

    /// Chooses `day` in the date field the tests know as `field` (DateField.swift, the export's
    /// and the search's days), in iOS's calendar as a person does: opened from its row (a
    /// button, which VoiceOver hears as the field's name with the day as its value), a month on
    /// or back for each between `shown` (the day it holds) and `day`, the day touched, and the
    /// calendar closed again with a touch beside it; the field then says the day. iOS
    /// names each day of its calendar with its weekday, month and number ("Wednesday, November
    /// 25"): found here by the month and the number alone, the number as a word of its own (not
    /// the 25 of 2025), in whichever order they stand.
    func chooseDay(_ day: Date, in field: String, shown: Date) {
        let calendar = Calendar.current
        let date = element(field)
        XCTAssertTrue(date.waitForExistence(timeout: 10), "the date field \(field)")
        date.tap()
        let days = app.datePickers.collectionViews.firstMatch
        XCTAssertTrue(days.waitForExistence(timeout: 10), "iOS's calendar: \(app.debugDescription)")
        let month = { (date: Date) in calendar.component(.year, from: date) * 12 + calendar.component(.month, from: date) }
        let steps = month(day) - month(shown)
        for _ in 0..<abs(steps) { app.buttons[steps < 0 ? "Previous Month" : "Next Month"].tap() }
        calendarDay(day, in: days).tap()
        touchBesidePopover()
        XCTAssertTrue(days.waitForNonExistence(timeout: 10), "iOS's calendar, closed: \(app.debugDescription)")
        let said = day.formatted(Date.FormatStyle(date: .abbreviated, time: .omitted).locale(Locale(identifier: "en")))
        XCTAssertEqual(date.value as? String, said, "the day \(field) says")
    }

    /// Whether each of `days` can be chosen in the calendar the date field `field` opens (in
    /// the month it shows), and the calendar closed again with a touch beside it.
    func choosable(in field: String, _ days: [(Date, Bool)]) {
        let date = element(field)
        XCTAssertTrue(date.waitForExistence(timeout: 10), "the date field \(field)")
        date.tap()
        let grid = app.datePickers.collectionViews.firstMatch
        XCTAssertTrue(grid.waitForExistence(timeout: 10), "the calendar of \(field)")
        for (day, can) in days {
            let button = calendarDay(day, in: grid)
            XCTAssertEqual(button.isEnabled, can, "\(button.label) to be chosen in \(field)")
        }
        touchBesidePopover()
        XCTAssertTrue(grid.waitForNonExistence(timeout: 10), "the calendar of \(field), closed")
    }

    /// Closes the popover that stands open (a date field's calendar) with a touch beside it, on
    /// iOS's region that dismisses it ("PopoverDismissRegion", the whole window under the
    /// popover; not a button, as iOS's compact date picker's was): at the screen's foot, or
    /// higher up where the popover reaches down to it.
    func touchBesidePopover() {
        let window = app.windows.firstMatch.frame
        let popover = app.popovers.firstMatch
        let over = popover.exists ? popover.frame : .null
        var at = CGPoint(x: window.midX, y: window.maxY - 30)
        if over.contains(at) { at.y = window.minY + 120 }
        app.coordinate(withNormalizedOffset: .zero).withOffset(CGVector(dx: at.x, dy: at.y)).tap()
    }

    /// The day `day` in iOS's calendar `days` (`chooseDay`), in the month it shows.
    func calendarDay(_ day: Date, in days: XCUIElement) -> XCUIElement {
        let name = day.formatted(Date.FormatStyle().month(.wide).locale(Locale(identifier: "en")))
        let number = Calendar.current.component(.day, from: day)
        let button = days.buttons.matching(NSPredicate(format: "label CONTAINS %@ AND label MATCHES %@", name, "(?s).*\\b\(number)\\b.*")).firstMatch
        XCTAssertTrue(button.waitForExistence(timeout: 10), "\(name) \(number) in iOS's calendar: \(app.debugDescription)")
        return button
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
    /// again while `element` is still there, three times at most. One that is not there yet
    /// is waited for first (`comes`).
    func tap(_ element: XCUIElement, until then: XCUIElement, _ what: String, timeout: TimeInterval = 60) {
        comes(element, or: then, timeout: timeout)
        for again in 0..<3 where element.exists {
            notNowToSavingThePassword(seconds: 0)
            // Touched before, and nothing yet: on a busy Mac that touch may still be on its way
            // to what it opens, and what was touched goes, or takes no other touch meanwhile (an
            // invitation being accepted: the nightly of 2026-12-25). Looked at in one go right
            // before the touch, as XCTest fails the test over a touch of what is not there.
            if again > 0 {
                if then.exists { return }
                guard let now = try? element.snapshot(), now.isEnabled else {
                    if then.waitForExistence(timeout: 8) { return }
                    continue
                }
            }
            element.tap()
            if then.waitForExistence(timeout: 8) { return }
        }
        XCTAssertTrue(then.waitForExistence(timeout: timeout), what)
    }

    /// Opens the panel behind the plus beside the box (AttachPanel.swift) until `shown` is
    /// there, and answers iOS's question whether the app may see the photos, which it asks as
    /// the panel first opens, "Allow Full Access", as scripts/ios.sh allows them. That
    /// allowance did not always reach the copies Xcode makes of a whole suite's second
    /// simulator (the Synapse runs of two nights, 2026-12-06 and 2026-12-10): the question
    /// stood over the screen that came next, in its picture and in front of its audit, which
    /// could not run then (Audit.swift); or XCTest answered it "Don't Allow" at the next
    /// touch, and the panel had no photos.
    func openAttachPanel(until shown: XCUIElement, _ what: String) {
        tap(element("attach"), until: shown, what)
        let allow = XCUIApplication(bundleIdentifier: "com.apple.springboard").buttons
            .matching(identifier: "kTCCServicePhotos-allow-button").element(boundBy: 0)
        // (Not asked where the panel shows the photos already, or the tile that asks for them.)
        let decided = app.descendants(matching: .any).matching(NSPredicate(
            format: "identifier IN {'recent-photo', 'recent-video', 'photos-allow', 'photos-more'}")).firstMatch
        let until = Date().addingTimeInterval(10)
        while !allow.exists, !decided.exists, Date() < until { Thread.sleep(forTimeInterval: 0.2) }
        guard allow.exists else { return }
        allow.tap()
        _ = allow.waitForNonExistence(timeout: 5)
        // (A second question of the kind, where iOS asks one: AttachPanelTests.)
        if allow.waitForExistence(timeout: 2) { allow.tap() }
        XCTAssertTrue(allow.waitForNonExistence(timeout: 10), "iOS's question for the photos, answered")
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
    /// 676.333333333333, which is no move anyone sees. (`within` more where a test says why.)
    func standsStill(_ element: XCUIElement, at place: CGRect, _ what: String, within: CGFloat = 0.1,
                     file: StaticString = #filePath, line: UInt = #line) {
        let now = element.frame
        let moved = [now.minX - place.minX, now.minY - place.minY,
                     now.width - place.width, now.height - place.height].map(abs).max() ?? 0
        XCTAssertLessThan(moved, within, "\(what): \(place) became \(now)", file: file, line: line)
    }

    /// How many points one of the screen's pixels is: a third on the iPhones the tests run on
    /// (from a picture of the screen, as `AuditScene` has it: XCUIScreen does not say).
    var onePixel: CGFloat {
        let window = app.windows.firstMatch.frame
        guard let image = XCUIScreen.main.screenshot().image.cgImage, image.height > 0, window.height > 0 else { return 1.0 / 3 }
        // (The longer sides of each, whichever way the picture is turned.)
        return max(window.width, window.height) / CGFloat(max(image.width, image.height))
    }

    /// Presses `element` long until `then` appears; as `tap(_:until:_:)`, again if iOS's
    /// password sheet took the press, and once it is there.
    func press(_ element: XCUIElement, until then: XCUIElement, _ what: String, timeout: TimeInterval = 30) {
        comes(element, or: then, timeout: timeout)
        for _ in 0..<3 where element.exists {
            notNowToSavingThePassword(seconds: 0)
            element.press(forDuration: 1)
            if then.waitForExistence(timeout: 8) { return }
        }
        XCTAssertTrue(then.waitForExistence(timeout: timeout), what)
    }

    /// Waits until `element` is there to be touched, or `then`, what touching it leads to,
    /// is there already: for up to `timeout`. Touched before it came, it was not touched at
    /// all, and `then` never came: a room's row right after the sign-in, before the list had
    /// it, and a message that the lab sent into the open thread a moment before it arrived
    /// there (ThreadTests, on a busy Mac, five runs in six, 2026-12-11).
    func comes(_ element: XCUIElement, or then: XCUIElement, timeout: TimeInterval) {
        let until = Date().addingTimeInterval(timeout)
        while !element.exists && !then.exists && Date() < until {
            Thread.sleep(forTimeInterval: 0.3)
        }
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

    /// Opens the lines that stand for several changes of the room (`RoomChangesLine`), as far as
    /// they are on screen, until the change that says `line` is there: who joined, was invited or
    /// left, a new name, a topic.
    func reveal(_ line: XCUIElement, _ what: String, timeout: TimeInterval = 30) {
        let closed = app.buttons.matching(identifier: "room-changes")
        let until = Date().addingTimeInterval(timeout)
        while !line.exists && Date() < until {
            notNowToSavingThePassword(seconds: 0)
            if let one = closed.allElementsBoundByIndex.last(where: { $0.isHittable }) { one.tap() }
            _ = line.waitForExistence(timeout: 1)
        }
        XCTAssertTrue(line.exists, what)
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

    /// Writes `text` where the keyboard is, without a touch on the field first: the field the
    /// tests know as `field` must have the keyboard by itself as it comes, as the field of a
    /// sheet that is there to be typed in has (`focusedAtOnce`). The words are then in it.
    func writeAtOnce(_ text: String, in field: String) {
        let box = element(field)
        XCTAssertTrue(box.waitForExistence(timeout: 30), "the field \(field)")
        notNowToSavingThePassword(seconds: 0)
        let has = XCTNSPredicateExpectation(predicate: NSPredicate(format: "hasKeyboardFocus == true"), object: box)
        XCTAssertEqual(XCTWaiter().wait(for: [has], timeout: 10), .completed, "the field \(field) with the keyboard, untouched")
        app.typeText(text)
        XCTAssertEqual(box.value as? String, text, "what was typed, in the field \(field)")
    }

    /// The person of that name among those a search for people found, once the server has
    /// answered.
    func found(_ name: String) -> XCUIElement {
        let row = element("pick \(name)")
        XCTAssertTrue(row.waitForExistence(timeout: 30), "\(name), found")
        return row
    }

    /// Whether the bar over the conversation shows one of `count` pinned messages (PinnedPage.swift).
    func pinnedBarCounts(_ count: Int) -> Bool {
        let preview = app.buttons["pinned-preview"]
        guard preview.exists else { return false }
        let label = preview.label
        return count == 1 ? label.hasPrefix("1 pinned message") : label.hasPrefix("Pinned message ") && label.contains(" of \(count)")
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
        shot(name, when: { _ in true })
    }

    /// Keep the very picture that passed the check, even when the screen is changing.
    func shot(_ name: String, when ready: (XCUIScreenshot) -> Bool) -> Bool {
        if Phone.here, !Phone.onlySmaltino(app) { return false }
        let screenshot = XCUIScreen.main.screenshot()
        // (Something that came over the app while the picture was taken is in it.)
        if Phone.here, !Phone.onlySmaltino(app) { return false }
        guard ready(screenshot) else { return false }
        let attachment = XCTAttachment(screenshot: screenshot)
        attachment.name = Phone.here ? "app-\(name)" : name
        attachment.lifetime = .keepAlways
        add(attachment)
        if let folder = ProcessInfo.processInfo.environment["SMALTINO_SHOTS"], !folder.isEmpty {
            let url = URL(fileURLWithPath: folder, isDirectory: true)
            try? FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
            try? screenshot.pngRepresentation.write(to: url.appendingPathComponent("\(name).png"))
        }
        audit(name, screenshot)
        return true
    }
}
