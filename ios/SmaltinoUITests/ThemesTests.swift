import CoreLocation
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

    /// The empty fields of adding an email address (AccountPages.swift, `AddEmail`) say what
    /// goes in them in the quiet role (on-surface-variant, `Text.quiet`), 4.5:1 or more on their
    /// row, in every theme and in light, dark and black: not in iOS's own grey for what an empty
    /// field shows, which was 1.7:1 to 2.4:1 there. The address first; then, once the lab
    /// server has mailed the code (the lab asaroton; the lab Synapse sends none, and there the
    /// address alone is measured), the code from the mail and the password. VoiceOver hears
    /// each by the same words. Each kept as `email-<theme>` and `email-code-<theme>`.
    func testTheEmptyFieldsOfAddingAnEmailAddressReadInEveryTheme() async throws {
        // (Every theme measured, even where one before it was not as it should be.)
        continueAfterFailure = true
        let lab = try Lab()
        let name = "eve\(Lab.run)"
        let me = try await lab.register(name, "eve-secret-1", signedIn: true)
        let mails = try await lab.sendsMail()
        if !mails { note("this lab server sends no mail: the address alone is measured") }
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
            try await promptReads(field, "Email address", look: look, ground: ground, shot: "email-\(look)")
            if mails {
                // The lab server mails the code: its field, and the password's, come in its place.
                let address = "\(name)-\(look)@example.org"
                field.typeText(address)
                app.buttons["email-send"].tap()
                let code = app.textFields["email-code"]
                XCTAssertTrue(code.waitForExistence(timeout: 30), "\(look): the field for the code from the mail")
                let mail = try await lab.mail(to: address)
                XCTAssertNotNil(mail.firstMatch(of: #/The code is: (\d+)/#), "\(look): the code in the mail")
                try await promptReads(code, "Code from the mail", look: look, ground: ground, shot: "email-code-\(look)")
                try await promptReads(app.secureTextFields["email-password"], "Password", look: look, ground: ground)
            }
            app.buttons["cancel"].tap()
            XCTAssertTrue(field.waitForNonExistence(timeout: 10), "\(look): the sheet, gone")
            closeAccount()
        }
    }

    /// The other fields that show what goes in them while they are empty, each in the quiet
    /// role (`Text.quiet`), 4.5:1 or more on its row, by day, by night and in black, and heard
    /// by VoiceOver by its name: rows of a form drawn by `Field` (a password, the status's
    /// words), the fields of the system's own drawing (one's name, a keyword of one's own, a
    /// new room's name, the room sought to join, a poll's question and its first answer). iOS
    /// shows a field's title, where it has no prompt of its own, in its own grey (1.7:1 to 2.4:1
    /// on the row); a prompt given without a colour of its own was the same grey. One's name is
    /// asked on a sheet at half height, which iOS draws as glass: on the row iOS gave it there
    /// the prompt was 4.50:1 in dark (#C6C6C6 on #535354, iPhone 18 Pro); on a solid one
    /// (`solidRows`) it is not left to what lies under the sheet. Each kept as
    /// `prompt-<look>-<field>`.
    func testEmptyFieldsSayWhatGoesInThemReadably() async throws {
        continueAfterFailure = true
        let lab = try Lab()
        let name = "fay\(Lab.run)"
        let me = try await lab.register(name, "fay-secret-1", signedIn: true)
        let room = "Glaze shelf \(Lab.run)"
        _ = try await me.createRoom(named: room, invite: [])
        signIn(lab, name, "fay-secret-1")
        XCTAssertTrue(app.buttons["room \(room)"].waitForExistence(timeout: 60), "the room, in the list")
        for look in ["light", "dark", "black"] {
            startAgain(in: look)
            func measured(_ field: XCUIElement, _ id: String, says prompt: String, named label: String? = nil) async throws {
                XCTAssertTrue(field.waitForExistence(timeout: 15), "\(look): the field \(id)")
                try await promptReads(field, prompt, named: label ?? prompt, look: "smaltino-\(look)", ground: nil, shot: "prompt-\(look)-\(id)")
            }

            // The account's: one's name emptied, the status's words, a password's three.
            openAccount()
            tap(element("change-name"), until: app.textFields["own-name"], "\(look): the field for one's name")
            let own = app.textFields["own-name"]
            own.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: 40))
            try await measured(own, "own-name", says: "Name")
            app.buttons["cancel"].tap()
            XCTAssertTrue(own.waitForNonExistence(timeout: 10), "\(look): the sheet for one's name, gone")
            tap(element("own-status"), until: app.textFields["status-text"], "\(look): the status")
            try await measured(app.textFields["status-text"], "status-text", says: "What are you up to?", named: "Status")
            app.buttons["cancel"].tap()
            XCTAssertTrue(app.textFields["status-text"].waitForNonExistence(timeout: 10), "\(look): the status, gone")
            reach(element("change-password"), "\(look): the way to another password")
            tap(element("change-password"), until: app.secureTextFields["password-old"], "\(look): the passwords")
            for (id, words) in [("password-old", "Current password"), ("password-new", "New password"), ("password-again", "New password again")] {
                try await measured(app.secureTextFields[id], id, says: words)
            }
            app.buttons["cancel"].tap()
            XCTAssertTrue(app.secureTextFields["password-old"].waitForNonExistence(timeout: 10), "\(look): the passwords, gone")
            closeAccount()

            // A keyword of one's own, in the settings.
            openSettings()
            let keyword = app.textFields["keyword-entry"]
            reach(keyword, "\(look): the keywords")
            try await measured(keyword, "keyword-entry", says: "A word of your own", named: "New keyword")
            closeAccount()

            // A new room's name, and the room sought to join, from the +.
            for (kind, id, words, label) in [("room", "room-name", "For example: Weekend plans", "Room name"),
                                             ("join", "join-sought", "pottery, or #pottery:example.org", "Room name or address")] {
                let plus = app.buttons["start"]
                XCTAssertTrue(plus.waitForExistence(timeout: 30), "\(look): the + over the rooms")
                tap(plus, until: app.buttons["start-\(kind)"], "\(look): what the + starts")
                app.buttons["start-\(kind)"].tap()
                try await measured(app.textFields[id], id, says: words, named: label)
                app.buttons["cancel"].tap()
                XCTAssertTrue(app.textFields[id].waitForNonExistence(timeout: 10), "\(look): \(kind), gone")
            }

            // A poll's question and its first answer.
            tap(app.buttons["room \(room)"], until: element("attach"), "\(look): the room")
            tap(element("attach"), until: element("attach-poll"), "\(look): what can be attached")
            element("attach-poll").tap()
            // (A field of several lines: its kind is iOS's to say.)
            try await measured(element("poll-question"), "poll-question", says: "Question")
            try await measured(app.textFields["poll-answer-0"], "poll-answer-0", says: "Answer 1")
            app.buttons["Cancel"].tap()
            XCTAssertTrue(element("poll-question").waitForNonExistence(timeout: 10), "\(look): the poll's form, gone")
            back()
        }
    }

    /// That the empty field `field` shows `prompt` in words of 4.5:1 or more on its row, the
    /// theme's (`ground`, where it has its own: waited for, the theme has then arrived) or a
    /// grey of no tint (iOS's own grounds, black's), and that VoiceOver hears it by `named`
    /// (the prompt itself where nil). Measured in the picture (the lower of four, a moment
    /// apart: a cursor blinks at the start of the field that has the keyboard, and the words are
    /// read from just after it); kept as `shot` where one is named.
    private func promptReads(_ field: XCUIElement, _ prompt: String, named: String? = nil, look: String, ground: UInt32?,
                             shot picture: String? = nil) async throws {
        let what = "\(look), \(field.identifier)"
        XCTAssertTrue(field.waitForExistence(timeout: 10), "\(what): the field")
        var measured: (ground: UInt32, ink: UInt32, ratio: Double)?
        try await eventually("\(what): the field's row in the theme's ground") {
            measured = self.prompt(in: field)
            guard let seen = measured?.ground else { return false }
            return ground.map { near(seen, $0) } ?? neutral(seen)
        }
        for _ in 0..<3 {
            Thread.sleep(forTimeInterval: 0.35)
            if let again = self.prompt(in: field), again.ratio < measured?.ratio ?? .infinity { measured = again }
        }
        if let picture { shot(picture) }
        let said = measured.map { String(format: "%.2f:1, #%06X on #%06X", $0.ratio, $0.ink, $0.ground) } ?? "nothing measured"
        note("\(what): empty, \(said); field \(field.frame), label \(field.label.debugDescription), placeholder \(String(describing: field.placeholderValue))")
        XCTAssertGreaterThanOrEqual(measured?.ratio ?? 0, 4.5, "\(what): what the empty field shows, readable, \(said)")
        XCTAssertEqual(field.label, named ?? prompt, "\(what): what VoiceOver hears the field by")
        // (A field of several lines says nothing of what it shows while empty to XCTest.)
        if field.elementType != .textView || field.placeholderValue != nil {
            XCTAssertEqual(field.placeholderValue, prompt, "\(what): what the empty field shows")
        }
    }

    /// The answer at the foot of where to forward a message, before a conversation is chosen
    /// ("Forward", SendTo.swift): out of reach, and still readable, 4.5:1 or more on its
    /// ground, in every theme and in light, dark and black (`answerOutOfReach`; iOS's own
    /// faded look was 1.1:1 on white). Each kept as `forward-out-of-reach-<theme>`.
    func testForwardOutOfReachReadsInEveryTheme() async throws {
        // (Every theme measured, even where one before it was not as it should be.)
        continueAfterFailure = true
        let lab = try Lab()
        let name = "una\(Lab.run)"
        let me = try await lab.register(name, "una-secret-1", signedIn: true)
        let room = "Glaze log"
        let roomId = try await me.createRoom(named: room, invite: [])
        _ = try await me.createRoom(named: "Notes", invite: [])
        try await me.send("Two coats on the rim", to: roomId)
        signIn(lab, name, "una-secret-1")
        let said = message("Two coats on the rim")
        let notes = element("forward-to Notes")
        // From the room list: the message chosen to forward, and where to.
        func whereTo(_ what: String) {
            touch(app.buttons["room \(room)"], until: said, "\(what): the conversation")
            press(said, until: element("action-select"), "\(what): choosing offered")
            tap(element("action-select"), until: element("choosing-bar"), "\(what): the bar of what is chosen")
            tap(element("forward-chosen"), until: notes, "\(what): where to forward it")
        }
        let looks: [(look: String, brightness: String, theme: String)] = [
            ("smaltino-light", "light", "smaltino"), ("solarized-light", "light", "solarized"),
            ("gruvbox-light", "light", "gruvbox"), ("catppuccin-light", "light", "catppuccin"),
            ("catppuccin-dark", "dark", "catppuccin"), ("gruvbox-dark", "dark", "gruvbox"),
            ("solarized-dark", "dark", "solarized"), ("nord", "dark", "nord"), ("dracula", "dark", "dracula"),
            ("one-dark", "dark", "one-dark"), ("tokyo-night", "dark", "tokyo-night"),
            ("smaltino-dark", "dark", "smaltino"), ("smaltino-black", "black", "smaltino"),
        ]
        let answer = app.buttons["send-to"]
        // The ground of the answer (a container's surface of the theme), as the picture has it now.
        func ground() -> UInt32? {
            guard answer.exists else { return nil }
            let frame = answer.frame
            return AuditScene(app, XCUIScreen.main.screenshot())
                .colours(in: frame.insetBy(dx: frame.width * 0.2, dy: frame.height * 0.25), minimumPixels: 8)?.ground
        }
        var brightness = ""
        var last: UInt32?
        for (look, wanted, theme) in looks {
            if wanted != brightness {
                brightness = wanted
                startAgain(in: wanted)
                whereTo(look)
                // (Started again in the theme the account has, which is this look's: the looks
                // change brightness within a theme.)
                last = nil
            }
            // Chosen for the account, as another device of it would; shown as it arrives: the
            // answer's ground another than the look's before.
            _ = try await lab.call("PUT", "/_matrix/client/v3/user/\(me.userId)/account_data/net.oele.smaltino.theme",
                                   ["theme": theme, "accent": "gold"], token: me.token)
            try await eventually("\(look): the theme's ground under Forward") {
                guard let now = ground() else { return false }
                return now != last
            }
            settle()
            last = ground()
            answerOutOfReach("Forward", look)
            shot("forward-out-of-reach-\(look)")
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

    // MARK: Bordered buttons

    /// Every look ThemesTests measures in, by its brightness (the app started again in each),
    /// and the theme the account holds in it.
    private static let borderedLooks: [(brightness: String, looks: [(look: String, theme: String)])] = [
        ("light", [("smaltino-light", "smaltino"), ("solarized-light", "solarized"), ("gruvbox-light", "gruvbox"),
                   ("catppuccin-light", "catppuccin")]),
        ("dark", [("catppuccin-dark", "catppuccin"), ("gruvbox-dark", "gruvbox"), ("solarized-dark", "solarized"),
                  ("nord", "nord"), ("dracula", "dracula"), ("one-dark", "one-dark"), ("tokyo-night", "tokyo-night"),
                  ("smaltino-dark", "smaltino")]),
        ("black", [("smaltino-black", "smaltino")]),
    ]

    /// The theme the account holds now, as `everyLook` chose it last: smaltino's own as an
    /// account comes.
    private var held = "smaltino"

    /// The bordered buttons (Buttons.swift: what matters beside or under the main thing), each
    /// where it stands, their words 4.5:1 or more on their own ground in every theme, in light,
    /// dark and black: in a conversation, the speed of someone's voice message and a picture of
    /// theirs that waits to be shown (what to do, and its name under it); Try again under one's
    /// own video that cannot be played here, on the viewer's black (among pictures: a video alone
    /// opens in Quick Look); the sheet of a place to send (Send this place, Share live
    /// location, where the device is known); and among the account's devices, Show a code to
    /// link a new one, Try again where the lab server cannot, and Verify in the row of a device
    /// nothing vouches for. iOS's own `.bordered` tints its ground with the accent over what
    /// lies under it, which left the words 3.0 to 4.4:1, by day too. Each kept as
    /// `bordered-<look>-<screen>`. (The lock's Use Face ID: the test after this one.)
    func testBorderedButtonsReadInEveryTheme() async throws {
        // (Every look measured, even where one before it was not as it should be.)
        continueAfterFailure = true
        let lab = try Lab()
        let run = Lab.run
        let name = "bea\(run)"
        let bea = try await lab.register(name, "bea-secret-1", signedIn: true)
        let cas = try await lab.register("cas\(run)", "cas-secret-1", signedIn: true)
        let room = "Kiln shelf"
        let roomId = try await cas.createRoom(named: room, invite: [bea.userId])
        try await bea.join(roomId)
        // Others' pictures wait until they are touched, in every room: the account's choice
        // (under both names of it, Matrix 1.20's and MSC4278's).
        for type in ["m.media_preview_config", "io.element.msc4278.media_preview_config"] {
            _ = try await lab.call("PUT", "/_matrix/client/v3/user/\(bea.userId)/account_data/\(type)",
                                   ["media_previews": "off", "invite_avatars": "on"], token: bea.token)
        }
        try await cas.sendFile(pngOf(.orange, width: 64, height: 48), named: "glaze.png", mime: "image/png", as: "m.image",
                               info: ["w": 64, "h": 48], to: roomId)
        try await cas.sendVoice(Data("not a sound".utf8), millis: 5000, loudness: (0..<40).map { 200 + $0 * 20 }, to: roomId)
        try await cas.send("the shelf is level", to: roomId)
        // A room of one's own pictures: a video among them, which is no video, opens in the app's
        // viewer (one alone would open in Quick Look), and cannot be played there.
        let films = "Kiln films"
        let filmsId = try await bea.createRoom(named: films, invite: [])
        try await bea.sendFile(pngOf(.blue, width: 64, height: 48), named: "kiln.png", mime: "image/png", as: "m.image",
                               info: ["w": 64, "h": 48], to: filmsId)
        try await bea.sendFile(Data("not a film".utf8), named: "kiln.mp4", mime: "video/mp4", as: "m.video",
                               info: ["w": 64, "h": 48, "duration": 1000], to: filmsId)
        // Where the device is, as `xcrun simctl location` says it: iOS finds it there, and the
        // place's sheet offers to share it as it changes (out of reach until then).
        XCUIDevice.shared.location = XCUILocation(location: CLLocation(latitude: 52.3702, longitude: 4.8952))
        signIn(lab, name, "bea-secret-1")
        XCTAssertTrue(app.buttons["room \(room)"].waitForExistence(timeout: 60), "the room, in the list")
        // Another device of the account's, which nothing vouches for (the app vouches for itself).
        let other = try await Peer.signIn(lab, name, "bea-secret-1")
        let choose = { (theme: String) in try await self.choose(theme, for: bea) }

        let said = message("the shelf is level")
        let speed = app.buttons["voice-speed"], waiting = element("media-hidden")
        let video = app.descendants(matching: .any).matching(NSPredicate(format: "identifier == 'media' AND label CONTAINS '0:01'")).firstMatch
        let again = app.buttons["Try again"]
        let send = app.buttons["send-place"], live = app.buttons["share-live"]
        let show = app.buttons["link-show"], linkAgain = app.buttons["qr-again"]
        let verify = app.buttons["verify \(other.client.deviceId())"]
        for (brightness, looks) in Self.borderedLooks {
            startAgain(in: brightness)

            // A conversation: someone's voice message, and a picture of theirs that waits.
            tap(app.buttons["room \(room)"], until: said, "\(brightness): the conversation")
            XCTAssertTrue(speed.waitForExistence(timeout: 30), "\(brightness): the voice message's speed")
            XCTAssertTrue(waiting.waitForExistence(timeout: 30), "\(brightness): the picture that waits")
            XCTAssertTrue(speed.isHittable && waiting.isHittable, "\(brightness): both in sight")
            try await everyLook(looks, "conversation", [
                ("the voice message's speed", speed, words(of:)),
                ("Show the picture", waiting, { self.line(1, of: $0) }),
                ("the picture's name", waiting, { self.line(2, of: $0) }),
            ], choose: choose)

            // A place to send, where the device is known.
            try await openPlace(brightness)
            XCTAssertTrue(send.isHittable, "\(brightness): Send this place, in sight")
            reach(live, "\(brightness): the way to share one's location as it changes")
            if send.isHittable {
                try await everyLook(looks, "place", [("Send this place", send, words(of:)),
                                                     ("Share live location", live, words(of:))], choose: choose)
            } else {
                try await everyLook(looks, "place-live", [("Share live location", live, words(of:))], choose: choose)
            }
            app.navigationBars["Location"].buttons["Cancel"].tap()
            XCTAssertTrue(element("map").waitForNonExistence(timeout: 10), "\(brightness): the place's sheet, gone")
            back()

            // One's own video, which cannot be played: Try again, on the viewer's black.
            tap(app.buttons["room \(films)"], until: video, "\(brightness): one's own pictures")
            tap(video, until: again, "\(brightness): the video, not played")
            try await everyLook(looks, "video", [("Try again", again, words(of:))], choose: choose)
            tap(element("picture-close"), until: video, "\(brightness): one's own pictures again")
            back()

            // The account's devices: linking a new one (Show a code; Try again where the lab
            // server cannot), and Verify in the row of the other device.
            openAccount()
            tap(element("devices"), until: app.buttons["link-device-open"], "\(brightness): the devices")
            tap(app.buttons["link-device-open"], until: show, "\(brightness): linking a new device")
            try await everyLook(looks, "link", [("Show a code", show, words(of:))], choose: choose)
            show.tap()
            if linkAgain.waitForExistence(timeout: 30) {
                try await everyLook(looks, "link-failed", [("Try again", linkAgain, words(of:))], choose: choose)
            } else {
                note("\(brightness): this lab server shows a code to link a device: no Try again to measure")
            }
            tap(app.buttons["qr-cancel"], until: app.buttons["link-device-open"], "\(brightness): the devices again")
            XCTAssertTrue(verify.waitForExistence(timeout: 90), "\(brightness): the way to verify the other device")
            reach(verify, "\(brightness): Verify, in sight")
            try await everyLook(looks, "devices", [("Verify", verify, words(of:))], choose: choose)
            closeAccount()
        }
        withExtendedLifetime(other) {}
    }

    /// The lock's Use Face ID (Lock.swift), bordered as the others are: its words 4.5:1 or more
    /// on its ground in every theme, in light, dark and black, the theme chosen while the app
    /// is locked, as another device of the account would, and shown as it arrives, its accent
    /// too. Each kept as `bordered-<look>-lock`.
    func testUseFaceIDOnTheLockReadsInEveryTheme() async throws {
        continueAfterFailure = true
        // (No face for the next test to be known by.)
        addTeardownBlock { Face.enrol(false) }
        let lab = try Lab()
        let name = "ines\(Lab.run)"
        let ines = try await lab.register(name, "ines-secret-1", signedIn: true)
        signIn(lab, name, "ines-secret-1")
        // A lock with a code, which the face opens too.
        Face.enrol(true)
        openSettings()
        let lock = toggle("app-lock")
        lock.coordinate(withNormalizedOffset: CGVector(dx: 0.92, dy: 0.5)).tap()
        for id in ["lock-new-code", "lock-new-code-again"] {
            let field = app.secureTextFields[id]
            XCTAssertTrue(field.waitForExistence(timeout: 30), "the field \(id)")
            enterWithKeyboard("2468", in: field)
            app.buttons["lock-next"].tap()
        }
        try await eventually("the lock on") { isOn(lock) }
        let face = toggle("app-lock-biometry")
        face.coordinate(withNormalizedOffset: CGVector(dx: 0.92, dy: 0.5)).tap()
        try await eventually("the face chosen") { isOn(face) }
        closeAccount()

        let use = app.buttons["lock-biometry"]
        var asked = false
        for (brightness, looks) in Self.borderedLooks {
            // Started again in it: locked at once, and the face asked for; one it does not know
            // shown, and iOS's question after it put away.
            app.terminate()
            app.launchArguments = ["--mute", "-brightness", brightness]
            app.launch()
            XCTAssertTrue(element("app-locked").waitForExistence(timeout: 60), "\(brightness): locked")
            if !asked {
                allowFace()
                asked = true
            }
            Thread.sleep(forTimeInterval: 2)
            Face.show(matching: false)
            Thread.sleep(forTimeInterval: 2)
            putAwayFaceQuestion()
            XCTAssertTrue(use.waitForExistence(timeout: 15), "\(brightness): the way to ask for the face again")
            try await everyLook(looks, "lock", [("Use Face ID", use, words(of:))]) { try await self.choose($0, for: ines) }
        }
    }

    /// Chooses the theme `theme` for the account, as another device of it would.
    private func choose(_ theme: String, for me: Someone) async throws {
        _ = try await me.lab.call("PUT", "/_matrix/client/v3/user/\(me.userId)/account_data/net.oele.smaltino.theme",
                                  ["theme": theme, "accent": "gold"], token: me.token)
    }

    /// Measures the words of `parts` (what each is, its button, and where its words are in it on
    /// the screen as it is then) in every look of `looks`, which share their brightness, on the screen as it
    /// stands: each look's theme chosen for the account (`choose`) and waited for, the one the
    /// account holds first. 4.5:1 or more on their own ground, as the picture has them; each
    /// look kept as `bordered-<look>-<screen>`.
    private func everyLook(_ looks: [(look: String, theme: String)], _ screen: String,
                           _ parts: [(what: String, button: XCUIElement, words: (XCUIElement) -> CGRect)],
                           choose: (String) async throws -> Void) async throws {
        // (A button that is not there has no frame to measure: said once, and the screen left.)
        for (what, button, _) in parts where !button.exists {
            XCTFail("\(screen): \(what), not there to be measured")
            return
        }
        // (The first part's ground and words, as the screen has them now: another theme
        // changes one or the other.)
        func seen() -> (ground: UInt32, ink: UInt32, ratio: Double)? {
            AuditScene(app, XCUIScreen.main.screenshot()).colours(in: parts[0].words(parts[0].button), minimumPixels: 8)
        }
        for (look, theme) in looks.filter({ $0.theme == held }) + looks.filter({ $0.theme != held }) {
            if theme != held {
                let before = seen()
                try await choose(theme)
                held = theme
                try await eventually("\(look), \(screen): drawn in its theme") {
                    guard let now = seen() else { return false }
                    guard let before else { return true }
                    return !near(now.ground, before.ground, by: 3) || !near(now.ink, before.ink, by: 3)
                }
            }
            settle()
            let scene = AuditScene(app, XCUIScreen.main.screenshot())
            for (what, button, words) in parts {
                let found = scene.colours(in: words(button), minimumPixels: 8)
                let said = found.map { String(format: "%.2f:1, #%06X on #%06X", $0.ratio, $0.ink, $0.ground) } ?? "nothing measured"
                note("\(look), \(screen): \(what), \(said)")
                XCTAssertGreaterThanOrEqual(found?.ratio ?? 0, 4.5, "\(look), \(screen): \(what), readable: \(said)")
            }
            shot("bordered-\(look)-\(screen)")
        }
    }

    /// Where a button's words are: the middle of it, inside its rounded ends (as the audit
    /// measures a button's words, `buttonLabelContrast`).
    private func words(of button: XCUIElement) -> CGRect {
        let frame = button.frame
        return frame.insetBy(dx: frame.width * 0.2, dy: frame.height * 0.25)
    }

    /// The first or the second line of a button of two lines (a picture that waits: what to do,
    /// and its name under it), inside its rounded corners.
    private func line(_ number: Int, of button: XCUIElement) -> CGRect {
        let frame = button.frame.insetBy(dx: 10, dy: 4)
        let half = frame.height / 2
        return number == 1 ? CGRect(x: frame.minX, y: frame.minY, width: frame.width, height: half * 0.9)
            : CGRect(x: frame.minX, y: frame.minY + half * 1.15, width: frame.width, height: half * 0.85)
    }

    // MARK: Words in the accent on a marked message

    /// The accent of each look (Theme.swift's primary), 0xRRGGBB: what its words are drawn in.
    private static let accents: [String: UInt32] = [
        "smaltino-light": 0x7E570F, "solarized-light": 0x005F96, "gruvbox-light": 0x9F3300, "catppuccin-light": 0x761DDD,
        "catppuccin-dark": 0xCEA9FA, "gruvbox-dark": 0xFF9246, "solarized-dark": 0x58B0FA, "nord": 0x9BD3E4,
        "dracula": 0xCBA6FF, "one-dark": 0x8FC9FF, "tokyo-night": 0x7DA5FA, "smaltino-dark": 0xF3BD6E,
        "smaltino-black": 0xF3BD6E,
    ]

    /// Words in the accent on the ground of a message that names the user (`InChat.mention`)
    /// and of one a search led to (the tertiary container), in every theme in light, dark and
    /// black: a link in each, and in the one that names the user a voice message's speed and a
    /// picture that waits (bordered, on a ground of their own: Buttons.swift). 4.5:1 or more on
    /// the ground under them, as the picture has them (pairs.json: the accent on both grounds).
    /// A link stood at 3.97:1 on Nord's mention ground and at 4.31:1 on Dracula's, as on the web
    /// and Android. Each look kept as `accent-<look>`.
    func testAccentWordsReadOnAMarkedMessageInEveryTheme() async throws {
        // (Every look measured, even where one before it was not as it should be.)
        continueAfterFailure = true
        let lab = try Lab()
        let run = Lab.run
        let name = "dot\(run)"
        let dot = try await lab.register(name, "dot-secret-1", signedIn: true)
        let eli = try await lab.register("eli\(run)", "eli-secret-1", signedIn: true)
        let room = "Glaze shelf"
        let roomId = try await eli.createRoom(named: room, invite: [dot.userId])
        try await dot.join(roomId)
        // Others' pictures wait until they are touched, in every room: the account's choice.
        for type in ["m.media_preview_config", "io.element.msc4278.media_preview_config"] {
            _ = try await lab.call("PUT", "/_matrix/client/v3/user/\(dot.userId)/account_data/\(type)",
                                   ["media_previews": "off", "invite_avatars": "on"], token: dot.token)
        }
        let naming: [String: Any] = ["m.mentions": ["user_ids": [dot.userId]]]
        func say(_ content: [String: Any]) async throws {
            _ = try await lab.call("PUT", "/_matrix/client/v3/rooms/\(roomId.addingPercentEncoding(withAllowedCharacters: .alphanumerics)!)/send/m.room.message/\(UUID().uuidString)",
                                   content, token: eli.token)
        }
        func uploaded(_ bytes: Data, _ file: String, _ mime: String) async throws -> String {
            let answer = try await lab.bytes("POST", "/_matrix/media/v3/upload?filename=\(file)", bytes, type: mime, token: eli.token)
            return (try JSONSerialization.jsonObject(with: answer) as? [String: Any])?["content_uri"] as! String
        }
        // A run of Eli's (the first with his name and picture over it): what a search will lead
        // to, a long link in it; then a long link alone that names Dot, a voice message and a
        // picture that name her. (Links long enough that their ground is most of the message.)
        try await eli.send("Shelf notes for the week", to: roomId)
        let firing = "https://example.org/kiln/celadon-firing-log-of-the-week"
        try await eli.send("The celadon firing log: \(firing)", html: "The celadon firing log: <a href=\"\(firing)\">\(firing)</a>", to: roomId)
        let glaze = "https://example.org/glaze/notes-on-the-tenmoku-and-shino"
        try await say(naming.merging(["msgtype": "m.text", "body": glaze, "format": "org.matrix.custom.html",
                                      "formatted_body": "<a href=\"\(glaze)\">\(glaze)</a>"]) { given, _ in given })
        let sound = try await uploaded(Data("not a sound".utf8), "voice.ogg", "audio/ogg")
        try await say(naming.merging([
            "msgtype": "m.audio", "body": "Voice message.ogg", "url": sound, "info": ["mimetype": "audio/ogg", "duration": 5000],
            "org.matrix.msc1767.audio": ["duration": 5000, "waveform": (0..<40).map { 200 + $0 * 20 }],
            "org.matrix.msc3245.voice": [String: Any](),
        ]) { given, _ in given })
        let picture = try await uploaded(pngOf(.orange, width: 64, height: 48), "glaze.png", "image/png")
        try await say(naming.merging(["msgtype": "m.image", "body": "glaze.png", "url": picture,
                                      "info": ["mimetype": "image/png", "w": 64, "h": 48]]) { given, _ in given })
        signIn(lab, name, "dot-secret-1")
        XCTAssertTrue(app.buttons["room \(room)"].waitForExistence(timeout: 60), "the room, in the list")

        let found = message("The celadon firing log"), named = message("notes-on-the-tenmoku")
        let speed = app.buttons["voice-speed"], waiting = element("media-hidden")
        let hit = app.descendants(matching: .any).matching(NSPredicate(format: "identifier == 'hit' AND label CONTAINS %@", "celadon")).firstMatch
        // A message of someone else's on its ground: the conversation's ground beside it left out
        // (17 points, MessageMeasure's gutter less its reach across: a few more).
        func inMessage(_ message: XCUIElement) -> CGRect {
            let frame = message.frame, beside: CGFloat = 24
            return CGRect(x: frame.minX + beside, y: frame.minY, width: frame.width - beside, height: frame.height)
        }
        for (brightness, looks) in Self.borderedLooks {
            startAgain(in: brightness)
            // The conversation, at the message a search found: marked while it is in sight.
            tap(app.buttons["room \(room)"], until: named, "\(brightness): the conversation")
            tap(app.buttons["room-search"], until: element("search"), "\(brightness): the search")
            let box = element("search")
            notNowToSavingThePassword(seconds: 0)
            box.tap()
            box.typeText("celadon\n")
            XCTAssertTrue(hit.waitForExistence(timeout: 30), "\(brightness): what the search found")
            hit.tap()
            XCTAssertTrue(found.waitForExistence(timeout: 60), "\(brightness): the message found, in the conversation")
            XCTAssertTrue(named.waitForExistence(timeout: 30) && speed.waitForExistence(timeout: 30) && waiting.waitForExistence(timeout: 30),
                          "\(brightness): what names the user, in sight with it")
            try await accentLooks(looks, [
                ("a link in a message a search led to", { inMessage(found) }),
                ("a link in a message that names the user", { inMessage(named) }),
                ("a voice message's speed in a message that names the user", { self.words(of: speed) }),
                ("Show the picture, in a message that names the user", { self.line(1, of: waiting) }),
            ]) { try await self.choose($0, for: dot) }
        }
    }

    /// Measures the words in the accent in each of `parts` (what it is, and where on the screen
    /// it is), in every look of `looks`, which share their brightness: each look's theme chosen
    /// for the account (`choose`) and waited for, the one the account holds first. The words
    /// are the colour near the look's accent (each channel within 12) that is drawn most often
    /// there, 6 times or more, and their ground the most common colour there: 4.5:1 or more,
    /// as the picture has them. Each look kept as `accent-<look>`.
    private func accentLooks(_ looks: [(look: String, theme: String)], _ parts: [(what: String, place: () -> CGRect)],
                             choose: (String) async throws -> Void) async throws {
        func grounds() -> [UInt32] {
            let screen = XCUIScreen.main.screenshot()
            return parts.compactMap { AuditScene(app, screen).colours(in: $0.place(), minimumPixels: 8)?.ground }
        }
        for (look, theme) in looks.filter({ $0.theme == held }) + looks.filter({ $0.theme != held }) {
            if theme != held {
                let before = grounds()
                try await choose(theme)
                held = theme
                try await eventually("\(look): drawn in its theme") {
                    let now = grounds()
                    return now.count == before.count && zip(now, before).contains { !near($0, $1, by: 3) }
                }
            }
            settle()
            let accent = Self.accents[look] ?? 0
            for (what, place) in parts {
                let seen = colours(in: place())
                var counts: [UInt32: Int] = [:]
                for pixel in seen { counts[UInt32(pixel.red) << 16 | UInt32(pixel.green) << 8 | UInt32(pixel.blue), default: 0] += 1 }
                let ground = counts.max { $0.value < $1.value }?.key
                let ink = counts.filter { $0.value >= 6 && near($0.key, accent, by: 12) }.max { $0.value < $1.value }?.key
                let ratio = ink.flatMap { ink in ground.map { AuditScene.ratio(ink, $0) } }
                let said = ratio.map { String(format: "%.2f:1, #%06X on #%06X", $0, ink!, ground!) } ?? String(format: "not in the accent #%06X", accent)
                note("\(look): \(what), \(said)")
                XCTAssertGreaterThanOrEqual(ratio ?? 0, 4.5, "\(look): \(what), readable: \(said)")
            }
            shot("accent-\(look)")
        }
    }

    /// Opens the sheet of a place to send, from the + beside the box, and waits until it knows
    /// where the device is (the way to share it as it changes in reach then).
    private func openPlace(_ what: String) async throws {
        let location = element("attach-location"), map = element("map")
        let allow = XCUIApplication(bundleIdentifier: "com.apple.springboard").buttons["Allow While Using App"]
        openAttachPanel(until: location, "\(what): what can be attached")
        try await eventually("\(what): the map", seconds: 30) {
            if allow.exists && allow.isHittable {
                allow.tap()
                return false
            }
            if map.exists { return true }
            if location.isHittable { location.tap() }
            return false
        }
        try await eventually("\(what): where the device is", seconds: 60) {
            if allow.exists && allow.isHittable {
                allow.tap()
                return false
            }
            return app.buttons["share-live"].isEnabled
        }
    }
}
