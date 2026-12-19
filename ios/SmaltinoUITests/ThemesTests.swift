import XCTest

/// The theme is the account's (the design lead, 2026-11-28): smaltino's own with one of its
/// accents (on iOS's own grounds), or one of the known colour schemes (on their own grounds),
/// chosen in the settings. Each is drawn in its ground and accent, a scheme that comes in dark
/// only is dark whatever was chosen, and what is chosen here is the account's, which another
/// device of it (the API, as the account) reads; what that one chooses, this one shows. As
/// Android's ThemesTest and the web's.
final class ThemesTests: RoomTest {
    /// Whether `seen` is `wanted` (0xRRGGBB), give or take what the picture's colours make of it.
    private func its(_ seen: (red: Int, green: Int, blue: Int), _ wanted: UInt32, by: Int = 4) -> Bool {
        abs(seen.red - Int((wanted >> 16) & 0xFF)) <= by && abs(seen.green - Int((wanted >> 8) & 0xFF)) <= by
            && abs(seen.blue - Int(wanted & 0xFF)) <= by
    }

    /// Every colour inside `frame` (in points), from one picture of the screen.
    private func colours(in frame: CGRect) -> [(red: Int, green: Int, blue: Int)] {
        let screenshot = XCUIScreen.main.screenshot().image
        guard let image = screenshot.cgImage else { return [] }
        let scale = CGFloat(image.width) / screenshot.size.width
        let area = CGRect(x: frame.minX * scale, y: frame.minY * scale, width: frame.width * scale, height: frame.height * scale)
            .integral.intersection(CGRect(x: 0, y: 0, width: image.width, height: image.height))
        guard let part = image.cropping(to: area) else { return [] }
        let (width, height) = (part.width, part.height)
        var pixels = [UInt8](repeating: 0, count: width * height * 4)
        guard let context = CGContext(data: &pixels, width: width, height: height, bitsPerComponent: 8, bytesPerRow: width * 4,
                                      space: CGColorSpace(name: CGColorSpace.sRGB)!,
                                      bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else { return [] }
        context.draw(part, in: CGRect(x: 0, y: 0, width: width, height: height))
        return stride(from: 0, to: pixels.count, by: 4).map { (Int(pixels[$0]), Int(pixels[$0 + 1]), Int(pixels[$0 + 2])) }
    }

    /// Waits until the page's ground beside the row of the theme `id` is `ground`, and its
    /// choice (the radio at its start, chosen) is drawn in `accent`: the theme's primary. (Not
    /// the sample at its end, which shows the theme's accent whatever the app is in.)
    private func shows(_ what: String, row id: String, ground: UInt32, accent: UInt32) async throws {
        let row = element("theme-\(id)")
        reach(row, "the row of \(id)")
        try await eventually("\(what): its ground", seconds: 30) {
            row.exists && its(colour(at: CGPoint(x: 4, y: row.frame.midY)), ground)
        }
        try await eventually("\(what): its accent in the chosen row's choice", seconds: 30) {
            row.exists && colours(in: CGRect(x: row.frame.minX, y: row.frame.minY, width: 64, height: row.frame.height))
                .contains { its($0, accent, by: 12) }
        }
        shot("theme-test-\(what)")
    }

    /// The settings opened anew, at their top: the page drawn down to a row is to be found again.
    private func settingsAgain() {
        closeAccount()
        openSettings()
    }

    /// What the account keeps of its theme, at the server.
    private func kept(_ me: Someone) async throws -> [String: String] {
        let answer = try await me.lab.call("GET", "/_matrix/client/v3/user/\(me.userId)/account_data/net.oele.smaltino.theme", token: me.token)
        return answer.compactMapValues { $0 as? String }
    }

    /// Chooses the theme `id` in the settings, which are open.
    private func chooseTheme(_ id: String) {
        let row = element("theme-\(id)")
        reach(row, "the theme \(id)")
        row.tap()
    }

    func testAThemeIsChosenAndIsTheAccountsOnEveryDevice() async throws {
        let lab = try Lab()
        let name = "tilde\(Lab.run)"
        // The account itself, through the API: another device of it.
        let me = try await lab.register(name, "tilde-secret-1", signedIn: true)
        signIn(lab, name, "tilde-secret-1")
        appearance("Light")
        openSettings()

        // Smaltino's own as it comes: iOS's grouped ground, the gold; by the app's name as it
        // is written.
        try await shows("smaltino", row: "smaltino", ground: 0xF2F2F7, accent: 0x7E570F)
        let own = element("theme-smaltino").label
        XCTAssertTrue(own.contains("Smaltino"), "Smaltino's own theme, by its name: \(own)")

        // Solarized, in light as light is chosen; the account keeps it.
        chooseTheme("solarized")
        try await shows("solarized-light", row: "solarized", ground: 0xFDF6E3, accent: 0x005F96)
        try await eventually("the account to keep Solarized") { try await kept(me) == ["theme": "solarized", "accent": "gold"] }
        XCTAssertFalse(element("accent-teal").exists, "no accents of smaltino's in Solarized")

        // Dracula is dark only: dark although light is chosen, and no choice of light or dark.
        chooseTheme("dracula")
        try await shows("dracula", row: "dracula", ground: 0x282A36, accent: 0xCBA6FF)
        reach(element("dark-only"), "word that Dracula is dark only")
        XCTAssertFalse(app.segmentedControls["appearance"].exists, "no choice of light or dark in Dracula")
        try await eventually("the account to keep Dracula") { try await kept(me) == ["theme": "dracula", "accent": "gold"] }

        // smaltino's own again, with teal: iOS's grounds, the teal as the accent.
        settingsAgain()
        chooseTheme("smaltino")
        let teal = element("accent-teal")
        reach(teal, "the teal")
        teal.tap()
        try await eventually("the account to keep the teal") { try await kept(me) == ["theme": "smaltino", "accent": "teal"] }
        settingsAgain()
        try await shows("smaltino-teal", row: "smaltino", ground: 0xF2F2F7, accent: 0x006A6A)

        // Chosen on the other device: shown here as it arrives.
        _ = try await lab.call("PUT", "/_matrix/client/v3/user/\(me.userId)/account_data/net.oele.smaltino.theme",
                               ["theme": "nord", "accent": "teal"], token: me.token)
        try await eventually("the accents gone, as Nord came", seconds: 30) { !element("accent-teal").exists }
        settingsAgain()
        try await shows("nord-from-elsewhere", row: "nord", ground: 0x2E3440, accent: 0x9BD3E4)
    }

    /// Pictures of the room list and a conversation in every theme, light and dark where it has
    /// both (`theme-<name>-rooms`, `theme-<name>-conversation`), for setting beside Android's
    /// and the web's.
    func testEveryThemePictured() async throws {
        let lab = try Lab()
        let name = "ada\(Lab.run)"
        let ada = try await lab.register(name, "ada-secret-1", signedIn: true)
        let bob = try await lab.register("bob\(Lab.run)", "bob-secret-1", signedIn: true)
        let room = "Glaze notes"
        let roomId = try await bob.createRoom(named: room, invite: [ada.userId])
        _ = try await bob.createRoom(named: "Kiln log", invite: [ada.userId])
        try await ada.join(roomId)
        _ = try await bob.send("The celadon came out greener than the test tile.", to: roomId)
        _ = try await ada.send("Two coats on the rim next time?", to: roomId)
        _ = try await bob.send("Yes: and fire it to cone 10. Notes at https://example.org/glaze", to: roomId)
        signIn(lab, name, "ada-secret-1")
        XCTAssertTrue(app.buttons["room \(room)"].waitForExistence(timeout: 60), "the room, in the list")

        let looks: [(look: String, brightness: String, theme: String, accent: String)] = [
            ("smaltino-light", "light", "smaltino", "gold"),
            ("smaltino-teal-light", "light", "smaltino", "teal"),
            ("solarized-light", "light", "solarized", "gold"),
            ("gruvbox-light", "light", "gruvbox", "gold"),
            ("catppuccin-light", "light", "catppuccin", "gold"),
            ("smaltino-dark", "dark", "smaltino", "gold"),
            ("solarized-dark", "dark", "solarized", "gold"),
            ("gruvbox-dark", "dark", "gruvbox", "gold"),
            ("catppuccin-dark", "dark", "catppuccin", "gold"),
            ("nord", "dark", "nord", "gold"),
            ("dracula", "dark", "dracula", "gold"),
            ("one-dark", "dark", "one-dark", "gold"),
            ("tokyo-night", "dark", "tokyo-night", "gold"),
        ]
        var brightness = ""
        for (look, wanted, theme, accent) in looks {
            if wanted != brightness {
                // Light or dark as the device has it chosen: the app started again in it.
                brightness = wanted
                app.terminate()
                app.launchArguments = ["--mute", "-brightness", wanted]
                app.launch()
                XCTAssertTrue(app.navigationBars.firstMatch.waitForExistence(timeout: 60), "the room list, in \(wanted)")
                notNowToSavingThePassword(seconds: 0)
                if app.buttons["room-title"].waitForExistence(timeout: 5) {
                    back()
                    _ = app.buttons["room-title"].waitForNonExistence(timeout: 10)
                }
            }
            // Chosen for the account, as another device of it would; shown as it arrives.
            _ = try await lab.call("PUT", "/_matrix/client/v3/user/\(ada.userId)/account_data/net.oele.smaltino.theme",
                                   ["theme": theme, "accent": accent], token: ada.token)
            try await Task.sleep(for: .seconds(2))
            shot("theme-\(look)-rooms")
            tap(app.buttons["room \(room)"], until: message("Two coats on the rim next time?"), "the conversation")
            try await Task.sleep(for: .seconds(1))
            shot("theme-\(look)-conversation")
            back()
            XCTAssertTrue(app.buttons["room \(room)"].waitForExistence(timeout: 15), "the list again")
        }
    }

    /// The empty field for an email address to add (AccountPages.swift, `AddEmail`) says
    /// what goes in it in the quiet role (on-surface-variant), 4.5:1 or more on its row, in
    /// every theme and in light, dark and black: not in iOS's own grey for what an empty
    /// field shows, which was 1.7:1 to 2.4:1 there. Measured in the picture (the lower of
    /// four, a moment apart: the cursor blinks at the field's start, and the words are read
    /// from just after it), on the row's ground, which is the theme's own where it has one.
    /// VoiceOver hears the field by the same words. Each kept as `email-<theme>`.
    func testTheEmptyEmailAddressReadsInEveryTheme() async throws {
        // (Every theme measured, even where one before it was not as it should be.)
        continueAfterFailure = true
        let lab = try Lab()
        let name = "eve\(Lab.run)"
        let me = try await lab.register(name, "eve-secret-1", signedIn: true)
        signIn(lab, name, "eve-secret-1")
        // Each theme in each brightness it has, with its rows' ground where it has its own
        // (surfaceContainer, Theme.swift); smaltino's own on iOS's greys (or black's).
        let looks: [(look: String, brightness: String, theme: String, ground: UInt32?)] = [
            ("smaltino-light", "light", "smaltino", nil),
            ("solarized-light", "light", "solarized", 0xF3EDDA),
            ("gruvbox-light", "light", "gruvbox", 0xF2E5BC),
            ("catppuccin-light", "light", "catppuccin", 0xE6E9EF),
            ("catppuccin-dark", "dark", "catppuccin", 0x2B2B3D),
            ("gruvbox-dark", "dark", "gruvbox", 0x32302F),
            ("solarized-dark", "dark", "solarized", 0x05323E),
            ("nord", "dark", "nord", 0x3B4252),
            ("dracula", "dark", "dracula", 0x343746),
            ("one-dark", "dark", "one-dark", 0x353B46),
            ("tokyo-night", "dark", "tokyo-night", 0x24283B),
            ("smaltino-dark", "dark", "smaltino", nil),
            ("smaltino-black", "black", "smaltino", nil),
        ]
        var brightness = ""
        for (look, wanted, theme, ground) in looks {
            if wanted != brightness {
                brightness = wanted
                startAgain(in: wanted)
            }
            // Chosen for the account, as another device of it would; shown as it arrives.
            _ = try await lab.call("PUT", "/_matrix/client/v3/user/\(me.userId)/account_data/net.oele.smaltino.theme",
                                   ["theme": theme, "accent": "gold"], token: me.token)
            try await Task.sleep(for: .seconds(2))
            openAccount()
            // (Drawn up to it: on an iPhone SE it is below the screen, and not there until then.)
            let add = element("add-email")
            reach(add, "\(look): the way to add an email address")
            tap(add, until: element("email-address"), "\(look): the sheet to add an email address")
            let field = app.textFields["email-address"]
            XCTAssertTrue(field.waitForExistence(timeout: 10), "\(look): the field")
            // Its row in the theme's ground: the theme has arrived.
            var measured: (ground: UInt32, ink: UInt32, ratio: Double)?
            try await eventually("\(look): the field's row in the theme's ground") {
                measured = prompt(in: field)
                guard let seen = measured?.ground else { return false }
                return ground.map { near(seen, $0) } ?? neutral(seen)
            }
            // The lower of four pictures a moment apart.
            for _ in 0..<3 {
                Thread.sleep(forTimeInterval: 0.35)
                if let again = prompt(in: field), again.ratio < measured?.ratio ?? .infinity { measured = again }
            }
            shot("email-\(look)")
            let said = measured.map { String(format: "%.2f:1, #%06X on #%06X", $0.ratio, $0.ink, $0.ground) } ?? "nothing measured"
            note("\(look): the empty email address, \(said); field \(field.frame), label \(field.label.debugDescription), placeholder \(String(describing: field.placeholderValue))")
            XCTAssertGreaterThanOrEqual(measured?.ratio ?? 0, 4.5, "\(look): the empty email address readable, \(said)")
            XCTAssertEqual(field.label, "Email address", "\(look): what VoiceOver hears the field by")
            XCTAssertEqual(field.placeholderValue, "Email address", "\(look): what the empty field shows")
            app.buttons["cancel"].tap()
            XCTAssertTrue(field.waitForNonExistence(timeout: 10), "\(look): the sheet, gone")
            closeAccount()
        }
    }

    /// The ground and the words in an empty field (in the picture as it is now): from 6
    /// points after its start, where the cursor stands, over half its width.
    private func prompt(in field: XCUIElement) -> (ground: UInt32, ink: UInt32, ratio: Double)? {
        let frame = field.frame
        guard frame.width > 40, frame.height > 8 else { return nil }
        let words = CGRect(x: frame.minX + 6, y: frame.minY, width: min(frame.width * 0.5, 160), height: frame.height)
        return AuditScene(app, XCUIScreen.main.screenshot()).colours(in: words, minimumPixels: 24)
    }

    /// Whether two colours 0xRRGGBB are the same, give or take what a picture makes of them.
    private func near(_ seen: UInt32, _ wanted: UInt32, by: Int = 8) -> Bool {
        [16, 8, 0].allSatisfy { abs(Int((seen >> $0) & 0xFF) - Int((wanted >> $0) & 0xFF)) <= by }
    }

    /// Whether a colour 0xRRGGBB is a grey of no tint: iOS's own grounds, and black's.
    private func neutral(_ seen: UInt32) -> Bool {
        let (red, green, blue) = (Int((seen >> 16) & 0xFF), Int((seen >> 8) & 0xFF), Int(seen & 0xFF))
        return max(red, green, blue) - min(red, green, blue) <= 4
    }
}
