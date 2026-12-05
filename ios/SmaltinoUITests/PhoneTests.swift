import XCTest

/// The test iPhone itself (scripts/ios-device.sh; skipped in a simulator): that it is set up
/// as the tests need it, as far as its Settings show, that its screen stays on through a
/// test that is longer than its Auto-Lock, and that no picture is kept of what is not
/// smaltino's. The Settings are read, never pictured (docs/IOS-DEVICE.md, "Privacy").
final class PhoneTests: AppTest {
    private let settings = XCUIApplication(bundleIdentifier: "com.apple.Preferences")
    private let springboard = XCUIApplication(bundleIdentifier: "com.apple.springboard")

    /// What the Settings say: no passcode (a test cannot open a phone with one), and, noted
    /// with the results, Auto-Lock and silent mode.
    func testThePhoneIsSetUpForTests() throws {
        try Phone.needed()
        var said: [String] = []
        said.append("Auto-Lock: \(look(in: ["Display & Brightness"], at: "Auto-Lock"))")
        said.append("Silent Mode: \(look(in: ["Sounds & Haptics"], at: "Silent Mode"))")
        // With a passcode, iOS asks for it before it shows this page.
        page(["Face ID & Passcode"])
        Thread.sleep(forTimeInterval: 2)
        let asked = settings.staticTexts.matching(NSPredicate(format: "label CONTAINS[c] 'Enter Passcode'")).firstMatch.exists
            || settings.secureTextFields.firstMatch.exists
        let off = settings.descendants(matching: .any).matching(NSPredicate(format: "label == 'Turn Passcode On'")).firstMatch.exists
        said.append("Passcode: \(off ? "off" : asked ? "ON (iOS asked for it)" : "not seen")")
        settings.terminate()
        Phone.keep("phone-settings", said.joined(separator: "\n"))
        XCTAssertFalse(asked, "the phone has a passcode: \(said.joined(separator: "; "))")
    }

    /// The app in front, untouched for longer than Auto-Lock: the screen stays on, as the
    /// app keeps it on in a run on the phone (`--stay-awake`).
    func testTheScreenStaysOnWhileTheAppIsInFront() async throws {
        try await staysOn(touching: false)
    }

    /// The same without `--stay-awake`, the app touched by the test once a minute: whether
    /// XCTest's touches count as someone using the phone. (What a run would come to if the
    /// app did not keep the screen on.)
    func testTheScreenStaysOnWhileATestTouchesIt() async throws {
        app.launchArguments.removeAll { $0 == "--stay-awake" }
        try await staysOn(touching: true)
    }

    /// No picture is kept while a notification's banner stands over the app, of whichever
    /// app it is (here one of smaltino's own: a message in another room than the one on
    /// screen, said as one from Apple would come, `--announce-arrivals`, as PushTests has
    /// it); one is again once it has gone. Notes how the banner was known (its label and
    /// identifier are smaltino's own).
    func testNoPictureIsKeptWhileABannerIsOverTheApp() async throws {
        try Phone.needed()
        let lab = try Lab()
        let run = Lab.run
        let me = "tea\(run)"
        let tea = try await lab.register(me, "tea-secret-1", signedIn: true)
        let ugo = try await lab.register("ugo\(run)", "ugo-secret-1", signedIn: true)
        let kiln = "Kiln \(run)"
        let glaze = "Glaze \(run)"
        let kilnId = try await ugo.createRoom(named: kiln, invite: [tea.userId])
        let glazeId = try await ugo.createRoom(named: glaze, invite: [tea.userId])
        try await tea.join(kilnId)
        try await tea.join(glazeId)

        app.launchArguments += ["--push-gateway", "https://push.invalid/_matrix/push/v1/notify",
                                "--push-token", String(repeating: "e5", count: 32), "--announce-arrivals"]
        signIn(lab, me, "tea-secret-1")
        let turnOn = app.buttons["notice Turn on"]
        XCTAssertTrue(turnOn.waitForExistence(timeout: 60), "the notice that offers notifications")
        for _ in 0..<3 where turnOn.exists {
            notNowToSavingThePassword(seconds: 0)
            turnOn.tap()
            let allow = springboard.buttons["Allow"]
            if allow.waitForExistence(timeout: 5) { allow.tap() }
            if turnOn.waitForNonExistence(timeout: 5) { break }
        }
        let kilnRow = app.buttons["room \(kiln)"]
        XCTAssertTrue(kilnRow.waitForExistence(timeout: 60), "the Kiln, in the list")
        tap(kilnRow, until: element("composer"), "the Kiln's conversation")
        try await Task.sleep(for: .seconds(2))
        var said = ["before: something over the app \(Phone.somethingOver)"]
        let before = shot("kiln-before-the-banner")

        let words = "The glaze is mixed \(run)."
        try await ugo.send(words, to: glazeId)
        let banner = Phone.notifications(springboard).matching(NSPredicate(format: "label CONTAINS %@", words)).firstMatch
        // (Its words are this run's own: whatever says them is smaltino's, also where the
        // narrowing above should not find it.)
        let ours = springboard.descendants(matching: .any).matching(NSPredicate(format: "label CONTAINS %@", words)).firstMatch
        let came = ours.waitForExistence(timeout: 30)
        let found = banner.exists
        said.append("the banner: \(came ? "came" : "never came"); found as smaltino's: \(found)")
        if came {
            said.append("its label: \(ours.label); identifier '\(ours.identifier)'; type \(ours.elementType.rawValue)")
        }
        let over = Phone.somethingOver
        let during = shot("must-not-be-kept")
        said.append("with it: something over the app \(over); picture kept \(during)")
        if came { _ = ours.waitForNonExistence(timeout: 30) }
        try await Task.sleep(for: .seconds(1))
        let after = shot("kiln-after-the-banner")
        said.append("after: something over the app \(Phone.somethingOver); picture kept \(after)")
        Phone.keep("banner-check", said.joined(separator: "\n"))

        XCTAssertTrue(before, "a picture of the app with nothing over it: \(said.joined(separator: "; "))")
        XCTAssertTrue(came, "the banner of the Glaze's message, over the Kiln")
        XCTAssertTrue(found, "the banner found as smaltino's (Phone.notifications): \(said.joined(separator: "; "))")
        XCTAssertTrue(over, "the banner seen as something over the app: \(said.joined(separator: "; "))")
        XCTAssertFalse(during, "a picture kept under the banner")
        XCTAssertTrue(after, "a picture once the banner has gone: \(said.joined(separator: "; "))")
    }

    // MARK: helpers

    private func staysOn(touching: Bool) async throws {
        try Phone.needed()
        let autoLock = look(in: ["Display & Brightness"], at: "Auto-Lock")
        settings.terminate()
        guard let seconds = Self.seconds(autoLock) else { throw XCTSkip("Auto-Lock is \(autoLock): nothing to wait out") }
        app.launch()
        let server = app.textFields["server"]
        XCTAssertTrue(server.waitForExistence(timeout: 30), "the sign-in form")
        let until = Date().addingTimeInterval(seconds + 45)
        while Date() < until {
            try await Task.sleep(for: .seconds(touching ? 60 : 15))
            if touching, app.state == .runningForeground { server.tap() }
        }
        shot("after-auto-lock-\(touching ? "touched" : "kept-on")")
        XCTAssertEqual(app.state, .runningForeground,
                       "the app, in front after \(Int(seconds + 45)) s (Auto-Lock: \(autoLock)); the screen went dark")
        Phone.wake()
    }

    /// Auto-Lock's words as seconds ("5 minutes", "30 seconds"); nil for "Never" or none.
    private static func seconds(_ words: String) -> Double? {
        let parts = words.split(separator: " ")
        guard parts.count == 2, let count = Double(parts[0]) else { return nil }
        return parts[1].hasPrefix("minute") ? count * 60 : count
    }

    /// The Settings opened anew, at the page that the rows `path` lead to.
    private func page(_ path: [String]) { Phone.settingsPage(path) }

    /// The row of the Settings that says `label`.
    private func row(_ label: String) -> XCUIElement { Phone.settingsRow(label) }

    /// What the row `label` says (its value), on the page `path` leads to. (No picture: the
    /// Settings are the phone's.)
    private func look(in path: [String], at label: String) -> String {
        page(path)
        let found = row(label)
        for _ in 0..<8 where !(found.exists && found.isHittable) { settings.swipeUp() }
        guard found.exists else { return "not found" }
        // The value is the row's own, or that of the cell it stands in.
        if let value = found.value as? String, !value.isEmpty { return value }
        let cell = settings.cells.containing(NSPredicate(format: "label == %@", label)).firstMatch
        if cell.exists, let value = cell.value as? String, !value.isEmpty { return value }
        let words = cell.exists ? cell.staticTexts.allElementsBoundByIndex.map(\.label).filter { $0 != label } : []
        return words.isEmpty ? "(no value)" : words.joined(separator: ", ")
    }
}
