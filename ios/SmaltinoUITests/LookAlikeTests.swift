import XCTest

/// The app looks as it does on Android and the web (MessageLook.swift, Palette.swift): a
/// conversation with every part of a message in it, by day and by night, measured where a
/// colour or a place can tell, and kept as pictures to set beside theirs.
final class LookAlikeTests: FurnitureTest {
    /// Every screen pictured is looked over for accessibility as well (Audit.swift).
    override var audited: Bool { true }

    /// A colour as the screen has it, 0xRRGGBB, and whether `seen` is it, give or take what
    /// the picture's colours make of it.
    private func its(_ seen: (red: Int, green: Int, blue: Int), _ wanted: UInt32) -> Bool {
        abs(seen.red - Int((wanted >> 16) & 0xFF)) <= 4 && abs(seen.green - Int((wanted >> 8) & 0xFF)) <= 4
            && abs(seen.blue - Int(wanted & 0xFF)) <= 4
    }

    /// How many of the points along the line across the screen at `y`, from `from` to `to`,
    /// are `wanted`.
    private func count(_ wanted: UInt32, y: CGFloat, from: CGFloat, to: CGFloat) -> Int {
        let screen = XCUIScreen.main.screenshot().image
        return stride(from: from, through: to, by: 2).filter { its(colour(at: CGPoint(x: $0, y: y), in: screen), wanted) }.count
    }

    /// Waits until the line across the screen at `y` between `from` and `to` is mostly `wanted`.
    private func along(_ wanted: UInt32, y: @escaping () -> CGFloat, from: @escaping () -> CGFloat, to: @escaping () -> CGFloat,
                       _ what: String) async throws {
        try await eventually(what, seconds: 20) {
            let points = Int((to() - from()) / 2) + 1
            return self.count(wanted, y: y(), from: from(), to: to()) * 3 >= points * 2
        }
    }

    /// Someone's own hue by their Matrix ID, as the app works it out (Palette.swift, `Hue`):
    /// the ground of the circle that stands in for their picture, by day and by night.
    private func hueGround(of id: String, dark: Bool) -> UInt32 {
        let light: [UInt32] = [0xD9F4E7, 0xDBE9FF, 0xEBE2FF, 0xFFE0EC, 0xFFE5CC, 0xD5F1F6]
        let night: [UInt32] = [0x0F3D2E, 0x12305C, 0x32205E, 0x521230, 0x4A2508, 0x0D3A45]
        var hash: Int32 = 0
        for unit in id.utf16 { hash = hash &* 31 &+ Int32(unit) }
        let which = Int(abs(Int64(hash)) % 6)
        return dark ? night[which] : light[which]
    }

    /// Chooses light, dark or black (as the segment says it) in the settings, and comes back
    /// to the rooms. (At an accessibility size of text, `chips`, the choices are a chip each,
    /// Choices.swift: the one with those words.)
    private func lookAs(_ which: String, chips: Bool = false) {
        openSettings("appearance")
        if chips {
            let chip = app.buttons.matching(NSPredicate(format: "identifier BEGINSWITH 'appearance-' AND label == %@", which)).firstMatch
            reach(chip, "the choice of light or dark")
            chip.tap()
            XCTAssertTrue(chip.isSelected, "\(which), chosen")
        } else {
            let choices = app.segmentedControls["appearance"]
            reach(choices, "the choice of light or dark")
            choices.buttons[which].tap()
            XCTAssertTrue(choices.buttons[which].isSelected, "\(which), chosen")
        }
        closeAccount()
    }

    /// The conversation to look at, made at the lab server: Bo's run of two messages (the
    /// first with Ada's reaction and Cy's, the second with a thread under it), Ada's own two
    /// (one an answer, with Bo's reaction), Cy's formatted message, Bo's mention of Ada, a
    /// picture by itself, a file, and Bo's last word, which Cy has read. Ada is the user.
    private func conversation(_ lab: Lab, _ run: String) async throws -> (me: String, room: String, bo: Someone, roomId: String) {
        let me = "ada\(run)"
        let ada = try await lab.register(me, "ada-secret-1", signedIn: true)
        let bo = try await lab.register("bo\(run)", "bo-secret-1", signedIn: true)
        let cy = try await lab.register("cy\(run)", "cy-secret-1", signedIn: true)
        let room = "Tea \(run)"
        let roomId = try await bo.createRoom(named: room, invite: [ada.userId, cy.userId])
        try await ada.join(roomId)
        try await cy.join(roomId)
        let first = try await bo.send("Hello from Bo, the kiln is at 800 degrees", to: roomId)
        let second = try await bo.send("a second one in the same run", to: roomId)
        let mine = try await ada.send("Hi Bo, from Ada", to: roomId)
        try await ada.sendEvent("m.room.message", [
            "msgtype": "m.text", "body": "> <\(bo.userId)> Hello\n\ntoo hot for the blue",
            "m.relates_to": ["m.in_reply_to": ["event_id": first]],
        ], to: roomId)
        try await bo.react(to: mine, with: "👍", in: roomId)
        try await ada.react(to: first, with: "❤️", in: roomId)
        try await cy.react(to: first, with: "❤️", in: roomId)
        try await cy.send("Code G-12 and a quote", html: "<p>Code <code>G-12</code> and</p><blockquote>a quote of two<br>lines</blockquote><pre><code>let glaze = 1;\n</code></pre>", to: roomId)
        try await bo.send("ada\(run): look at this", html: "<a href=\"https://matrix.to/#/\(ada.userId)\">ada\(run)</a>: look at this",
                          mentioning: [ada.userId], to: roomId)
        let wall = try await lab.bytes("POST", "/_matrix/media/v3/upload?filename=wall.png", pngOf(.systemBlue, width: 160, height: 120),
                                       type: "image/png", token: bo.token)
        let address = (try JSONSerialization.jsonObject(with: wall) as? [String: Any])?["content_uri"] as! String
        try await bo.sendEvent("m.room.message", [
            "msgtype": "m.image", "body": "wall.png", "url": address,
            "info": ["mimetype": "image/png", "w": 1600, "h": 1200, "size": wall.count],
        ], to: roomId)
        try await bo.sendFile(Data(repeating: 7, count: 24680), named: "notes.pdf", mime: "application/pdf", as: "m.file", to: roomId)
        try await bo.sendEvent("m.room.message", [
            "msgtype": "m.text", "body": "in the thread", "m.relates_to": ["rel_type": "m.thread", "event_id": second],
        ], to: roomId)
        let last = try await bo.send("the last word", to: roomId)
        _ = try await lab.call("POST", "/_matrix/client/v3/rooms/\(cy.quoted(roomId))/receipt/m.read/\(cy.quoted(last))", [:], token: cy.token)
        return (me, room, bo, roomId)
    }

    /// Everyone else's messages on a grey ground a little off the conversation's white, the
    /// user's own a step darker on the right, one that names the user in the theme's light
    /// gold; the sender's picture in their own colour at the top of their run, over the
    /// ground's corner; the time in the ground's corner beside the last words; the user's
    /// own reaction filled; a picture by itself as wide as a ground may be; a day between two
    /// thin lines; the mark that one's latest message is with the server. By day, then by
    /// night, where the grounds are dark greys.
    func testAConversationLooksAsOnAndroidAndTheWeb() async throws {
        let lab = try Lab()
        let (me, room, bo, _) = try await conversation(lab, Lab.run)
        signIn(lab, me, "ada-secret-1")
        tap(app.buttons["room \(room)"], until: message("the last word"), "the conversation")
        let window = app.windows.firstMatch.frame

        // Bo's last word: on the conversation's grey ground (#ECECEC), from 17 points into its
        // row, where its picture would stand.
        let last = message("the last word")
        try await along(0xECECEC, y: { last.frame.minY + 3 }, from: { last.frame.minX + 32 }, to: { last.frame.minX + 70 },
                        "Bo's message on the grey ground")
        // The time beside its words, in the ground's corner: one line high, not two.
        XCTAssertLessThan(last.frame.height, 46, "the time beside the last words, not under them: \(last.frame)")
        // The picture by itself, as wide as a message's ground may be: 78% of the screen.
        let picture = app.descendants(matching: .any).matching(NSPredicate(format: "identifier == 'media' AND label CONTAINS 'picture'")).firstMatch
        XCTAssertTrue(picture.waitForExistence(timeout: 30), "the picture")
        shot("alike-bottom")
        for _ in 0..<20 where abs(picture.frame.width - window.width * 0.78) >= 4 { try await Task.sleep(for: .milliseconds(500)) }
        XCTAssertLessThan(abs(picture.frame.width - window.width * 0.78), 4, "the picture as wide as a ground: \(picture.frame) in \(window)")
        let file = app.descendants(matching: .any).matching(NSPredicate(format: "identifier == 'media' AND label CONTAINS 'notes.pdf'")).firstMatch
        XCTAssertTrue(file.exists && file.label.contains("PDF · 25 kB"), "the file by its name, kind and size: \(file.exists ? file.label : "none")")

        // Bo's mention of Ada on the theme's light gold (#FFDDB1), under his name.
        let mention = message("look at this")
        try await along(0xFFDDB1, y: { mention.frame.maxY - 3 }, from: { mention.frame.minX + 32 }, to: { mention.frame.minX + 70 },
                        "the mention on the light gold")

        // Further up: Bo's first message, his picture at its top left, over its ground's
        // corner, in his own colour; Ada's heart filled; Ada's own on the right, darker.
        let hello = message("Hello from Bo")
        let mine = message("Hi Bo, from Ada")
        // (Its top clear of the bar over the conversation, where his picture is: with code and
        // a quote drawn as on the web, Cy's message is taller, and a message can be hittable
        // with its top under the bar.)
        let title = element("room-title")
        let boInSight = { hello.exists && hello.isHittable && hello.frame.minY > title.frame.maxY + 24 && mine.exists && mine.isHittable }
        for _ in 0..<6 where !boInSight() {
            app.windows.firstMatch.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.3))
                .press(forDuration: 0.1, thenDragTo: app.windows.firstMatch.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.6)))
        }
        XCTAssertTrue(hello.isHittable, "Bo's first message in sight")
        try await along(hueGround(of: bo.userId, dark: false), y: { hello.frame.minY + 18 },
                        from: { hello.frame.minX + 2 }, to: { hello.frame.minX + 6 }, "Bo's picture at the top left of his run")
        try await along(0xDFDFDF, y: { mine.frame.minY + 3 }, from: { mine.frame.maxX - 40 }, to: { mine.frame.maxX - 14 },
                        "Ada's own message a step darker")
        XCTAssertGreaterThan(mine.frame.minX, window.width / 3, "Ada's own on the right")
        shot("alike-top")
        let reactions = app.descendants(matching: .any).matching(identifier: "reaction")
        let heart = reactions.matching(NSPredicate(format: "label BEGINSWITH %@", "❤️")).firstMatch
        XCTAssertTrue(heart.exists, "Ada's heart under Bo's message: \(reactions.allElementsBoundByIndex.map(\.label))")
        try await along(0xFADEBC, y: { heart.frame.midY }, from: { heart.frame.minX + 3 }, to: { heart.frame.minX + 7 },
                        "Ada's own reaction filled")
        XCTAssertLessThan(abs(heart.frame.minY - hello.frame.maxY), 3, "the reactions lying at the ground's foot")
        // The thread's summary on the ground of the message it hangs under.
        let thread = element("thread-under")
        let second = message("a second one in the same run")
        XCTAssertTrue(second.frame.contains(CGPoint(x: thread.frame.midX, y: thread.frame.midY)), "the thread on its message's ground")

        // A day between two thin lines (#D4D4D4).
        let day = app.buttons["day-line"]
        for _ in 0..<6 where !(day.exists && day.isHittable && day.frame.minY > title.frame.maxY + 24) {
            app.windows.firstMatch.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.3))
                .press(forDuration: 0.1, thenDragTo: app.windows.firstMatch.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.7)))
        }
        try await along(0xD4D4D4, y: { day.frame.midY }, from: { day.frame.minX + 4 }, to: { day.frame.minX + 40 }, "the day's lines")
        shot("alike-start")

        // One's own latest message, once the server has it: the mark that says so, under it
        // on the right.
        let composer = element("composer")
        composer.tap()
        composer.typeText("and the glaze")
        app.buttons["send"].tap()
        let sent = element("sent-mark")
        XCTAssertTrue(sent.waitForExistence(timeout: 30), "the mark that it was sent")
        let glaze = message("and the glaze")
        XCTAssertGreaterThan(sent.frame.minY, glaze.frame.maxY - 1, "under the message")
        XCTAssertGreaterThan(sent.frame.minX, glaze.frame.midX, "on the right")
        shot("alike-sent")

        // By night: the grounds dark greys (#242424, one's own #313131).
        back()
        lookAs("Dark")
        tap(app.buttons["room \(room)"], until: glaze, "the conversation, by night")
        try await along(0x313131, y: { glaze.frame.minY + 3 }, from: { glaze.frame.maxX - 40 }, to: { glaze.frame.maxX - 14 },
                        "one's own by night")
        try await along(0x242424, y: { last.frame.minY + 3 }, from: { last.frame.minX + 32 }, to: { last.frame.minX + 70 },
                        "Bo's by night")
        shot("alike-dark-bottom")
        for _ in 0..<3 {
            app.windows.firstMatch.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.3))
                .press(forDuration: 0.1, thenDragTo: app.windows.firstMatch.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.7)))
        }
        shot("alike-dark-top")

        // In black: the grounds as by night, on the conversation's pure black beside them.
        back()
        lookAs("Black")
        tap(app.buttons["room \(room)"], until: glaze, "the conversation, in black")
        try await along(0x313131, y: { glaze.frame.minY + 3 }, from: { glaze.frame.maxX - 40 }, to: { glaze.frame.maxX - 14 },
                        "one's own in black")
        try await along(0x242424, y: { last.frame.minY + 3 }, from: { last.frame.minX + 32 }, to: { last.frame.minX + 70 },
                        "Bo's in black")
        try await along(0x000000, y: { last.frame.minY + 3 }, from: { window.width - 40 }, to: { window.width - 12 },
                        "the conversation's pure black beside Bo's")
        shot("alike-black-bottom")
    }

    /// A picture of the screen, its points read once, to look along many lines of it.
    private struct Seen {
        let bytes: [UInt8]
        let width: Int
        let height: Int
        let scale: CGFloat

        init(_ screenshot: UIImage) {
            let image = screenshot.cgImage!
            (width, height) = (image.width, image.height)
            scale = CGFloat(image.width) / screenshot.size.width
            var bytes = [UInt8](repeating: 0, count: image.width * image.height * 4)
            let context = CGContext(data: &bytes, width: image.width, height: image.height, bitsPerComponent: 8,
                                    bytesPerRow: image.width * 4, space: CGColorSpace(name: CGColorSpace.sRGB)!,
                                    bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
            context.draw(image, in: CGRect(x: 0, y: 0, width: image.width, height: image.height))
            self.bytes = bytes
        }

        /// The colour at a pixel (`column`, `row`), from the top left.
        func at(_ column: Int, _ row: Int) -> (red: Int, green: Int, blue: Int) {
            guard column >= 0, column < width, row >= 0, row < height else { return (-1, -1, -1) }
            let at = (row * width + column) * 4
            return (Int(bytes[at]), Int(bytes[at + 1]), Int(bytes[at + 2]))
        }

        /// Along each line of pixels across `box` (in points), where `wanted` is: its runs, from
        /// where each begins and how long it is, in points.
        func runs(of wanted: (Int, Int, Int)) -> (CGRect) -> [(y: CGFloat, runs: [(x: CGFloat, width: CGFloat)])] {
            { box in
                let (left, right) = (Int(box.minX * scale), Int(box.maxX * scale))
                var lines: [(y: CGFloat, runs: [(x: CGFloat, width: CGFloat)])] = []
                for row in Int(box.minY * scale)..<Int(box.maxY * scale) {
                    var runs: [(x: CGFloat, width: CGFloat)] = []
                    var begun: Int?
                    for column in left...right {
                        let alike = column < right && same(at(column, row), wanted)
                        if alike, begun == nil { begun = column }
                        if !alike, let from = begun {
                            runs.append((CGFloat(from) / scale, CGFloat(column - from) / scale))
                            begun = nil
                        }
                    }
                    lines.append((CGFloat(row) / scale, runs))
                }
                return lines
            }
        }

        /// Whether `seen` is `wanted`, give or take what the picture's colours make of it.
        private func same(_ seen: (red: Int, green: Int, blue: Int), _ wanted: (Int, Int, Int)) -> Bool {
            let red = abs(seen.red - wanted.0)
            let green = abs(seen.green - wanted.1)
            let blue = abs(seen.blue - wanted.2)
            return red <= 4 && green <= 4 && blue <= 4
        }
    }

    private func rgb(_ colour: UInt32) -> (Int, Int, Int) {
        (Int((colour >> 16) & 0xFF), Int((colour >> 8) & 0xFF), Int(colour & 0xFF))
    }

    /// Looks at a message with code among its words, a quote and a block of code, as the web
    /// draws them: the code among words on a ground of the line colour (`edge`) with round
    /// corners, the block of code on a wider one, the quote behind a bar of that colour three
    /// points wide where the words begin, its words in the quiet colour (`quiet`, none in the
    /// words' own `ink`), 16 points between the quote and the block, and the time under the
    /// block. Returns what it found, to be said where an assertion fails.
    private func codeAndQuoteLook(_ message: XCUIElement, edge: UInt32, quiet: UInt32, ink: UInt32, _ when: String) -> String {
        let box = message.frame
        let seen = Seen(XCUIScreen.main.screenshot().image)
        let lines = seen.runs(of: rgb(edge))(box)
        // The block of code: lines with a run of its ground at least 60 points long.
        let block = lines.filter { $0.runs.contains { $0.width >= 60 } }
        guard let blockTop = block.first?.y, let blockFoot = block.last?.y,
              let left = block.flatMap({ $0.runs.filter { $0.width >= 60 }.map(\.x) }).min() else {
            XCTFail("\(when): no block of code on the line colour in \(box)")
            return ""
        }
        let blockWidest = block.flatMap { $0.runs.map(\.width) }.max() ?? 0
        let blockTopWidth = block.first?.runs.map(\.width).max() ?? 0
        // The quote's bar: lines over the block with a run 2 to 4.5 points long where the block
        // begins, and nothing longer there.
        let bar = lines.filter { line in
            line.y < blockTop && line.runs.contains { abs($0.x - left) < 1.5 && $0.width >= 2 && $0.width <= 4.5 }
        }
        guard let barTop = bar.first?.y, let barFoot = bar.last?.y else {
            XCTFail("\(when): no bar beside the quote, where the block begins (\(left)) in \(box)")
            return ""
        }
        // The code among words: over the bar, lines with a run of its ground 20 points long or more.
        let inline = lines.filter { $0.y < barTop && $0.runs.contains { $0.width >= 20 } }
        let inlineWidest = inline.flatMap { $0.runs.map(\.width) }.max() ?? 0
        let inlineTopWidth = inline.first?.runs.map(\.width).max() ?? 0
        let inlineFrom: CGFloat = inline.first?.y ?? -1
        let inlineTo: CGFloat = inline.last?.y ?? -1
        let found = [
            "block \(blockTop)–\(blockFoot) from \(left), \(blockWidest) wide (\(blockTopWidth) at its top)",
            "bar \(barTop)–\(barFoot) (\(bar.count) lines)",
            "code among words \(inlineFrom)–\(inlineTo), \(inlineWidest) wide (\(inlineTopWidth) at its top)",
            "message \(box)",
        ].joined(separator: "; ")
        XCTAssertGreaterThan(barFoot - barTop, 30, "\(when): the bar as high as the quote's two lines: \(found)")
        XCTAssertEqual(Double(bar.count) / Double(seen.scale), Double(barFoot - barTop), accuracy: 1, "\(when): the bar unbroken: \(found)")
        XCTAssertEqual(blockTop - barFoot, 16, accuracy: 1.5, "\(when): 16 points under the quote: \(found)")
        XCTAssertGreaterThan(blockFoot - blockTop, 25, "\(when): the block's ground, with room above and under its line: \(found)")
        XCTAssertGreaterThan(blockWidest - blockTopWidth, 2, "\(when): the block's corners rounded: \(found)")
        XCTAssertGreaterThan(box.maxY - blockFoot, 12, "\(when): the time under the block: \(found)")
        XCTAssertFalse(inline.isEmpty, "\(when): a ground behind the code among the words: \(found)")
        XCTAssertTrue((25...75).contains(inlineWidest), "\(when): as wide as its four letters and a little room: \(found)")
        XCTAssertGreaterThan(inlineWidest - inlineTopWidth, 1, "\(when): its corners rounded: \(found)")
        if let inlineFoot = inline.last?.y {
            XCTAssertTrue((13...23).contains(barTop - inlineFoot), "\(when): some 16 points between the words and the quote: \(found)")
        }
        // The quote's words in the quiet colour, none in the words' own.
        let quote = CGRect(x: left + 6, y: barTop, width: box.maxX - left - 6, height: barFoot - barTop)
        let quietLines = seen.runs(of: rgb(quiet))(quote).filter { !$0.runs.isEmpty }.count
        let inkLines = seen.runs(of: rgb(ink))(quote).filter { !$0.runs.isEmpty }.count
        XCTAssertGreaterThan(quietLines, 6, "\(when): the quote's words in the quiet colour: \(found)")
        XCTAssertEqual(inkLines, 0, "\(when): none in the words' own colour: \(found)")
        return found
    }

    /// Code and quotes use the same style on all platforms: code among words on a
    /// rounded ground of the line colour in letters of a fixed width; a block of code on a
    /// rounded ground of the same, with room inside it; a quote behind a bar of the line colour
    /// at its left, its words upright and quiet; 16 points under each. By day and by night,
    /// and read out as its words, in order.
    func testCodeAndQuotesLookAsOnTheWeb() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "ivy\(run)"
        let ivy = try await lab.register(me, "ivy-secret-1", signedIn: true)
        let jo = try await lab.register("jo\(run)", "jo-secret-1", signedIn: true)
        let room = "Code \(run)"
        let roomId = try await jo.createRoom(named: room, invite: [ivy.userId])
        try await ivy.join(roomId)
        try await jo.send("Code G-12 and a quote", html: "<p>Code <code>G-12</code> and</p><blockquote>a quote of two<br>lines</blockquote>"
                          + "<pre><code>let glaze = 1;\n</code></pre>", to: roomId)
        try await jo.send("said and answered", html: "<blockquote><p>it was said</p></blockquote><p>and answered</p>", to: roomId)

        signIn(lab, me, "ivy-secret-1")
        tap(app.buttons["room \(room)"], until: message("and answered"), "the conversation")
        let code = message("Code G-12")
        XCTAssertTrue(code.waitForExistence(timeout: 30), "the message with code and a quote")
        // Read out as its words, in order: the code among them without the room at its ends.
        let said = code.label
        let places = ["Code G-12 and", "a quote of two", "lines", "let glaze = 1;"].map { said.range(of: $0)?.lowerBound }
        XCTAssertFalse(places.contains(nil), "every part read out: \(said)")
        XCTAssertEqual(places.compactMap { $0 }, places.compactMap { $0 }.sorted(), "in order: \(said)")
        // (Give the grounds a moment to be drawn.)
        try await Task.sleep(for: .seconds(1))
        shot("code-quote")
        _ = codeAndQuoteLook(code, edge: 0xD4D4D4, quiet: 0x5E5E5E, ink: 0x000000, "by day")
        // A quote and words under it: the time beside the words' last line.
        let answered = message("and answered")
        XCTAssertLessThan(answered.frame.height, 75, "the quote, 16 points, and one line with the time beside it: \(answered.frame)")

        back()
        lookAs("Dark")
        tap(app.buttons["room \(room)"], until: code, "the conversation, by night")
        try await Task.sleep(for: .seconds(1))
        shot("code-quote-dark")
        _ = codeAndQuoteLook(code, edge: 0x3A3A3A, quiet: 0xB3B3B3, ink: 0xFFFFFF, "by night")
    }

    /// A table as the screen shows it in `box`: its lines across, from the top (each where it
    /// is, where it begins and how wide it is), told from other things of the line colour (code's
    /// ground) by being 100 points wide or more; through the middle of each row between them,
    /// where the lines down are (as thin as a line is); and whether there is a ground of the
    /// line colour in the row, 20 points wide or more (code's, over or under its letters).
    private func tableSeen(in box: CGRect, line: UInt32)
        -> (seen: Seen, across: [(y: CGFloat, x: CGFloat, width: CGFloat)], down: [[CGFloat]], grounds: [Bool]) {
        let seen = Seen(XCUIScreen.main.screenshot().image)
        let runs = seen.runs(of: rgb(line))
        var across: [(y: CGFloat, x: CGFloat, width: CGFloat)] = []
        var last: CGFloat = -10
        for row in runs(box) {
            guard let run = row.runs.first(where: { $0.width >= 100 }) else { continue }
            // (A line is some pixels high: its first is where it is.)
            if row.y - last > 1.5 / seen.scale { across.append((row.y, run.x, run.width)) }
            last = row.y
        }
        var down: [[CGFloat]] = []
        var grounds: [Bool] = []
        for (above, under) in zip(across, across.dropFirst()) {
            func at(_ part: CGFloat) -> [(x: CGFloat, width: CGFloat)] {
                runs(CGRect(x: box.minX, y: above.y + (under.y - above.y) * part, width: box.width, height: 2 / seen.scale)).first?.runs ?? []
            }
            let middle = at(0.5)
            // (A line down is there a quarter of the way down the row and three quarters of
            // it as well: the edge of a letter is not, in the same place.)
            let (high, low) = (at(0.25), at(0.75))
            let thin = middle.filter { (0.6...1.7).contains($0.width) }.map(\.x)
            down.append(thin.filter { x in high.contains { abs($0.x - x) < 0.2 } && low.contains { abs($0.x - x) < 0.2 } })
            let row = CGRect(x: box.minX, y: above.y + 2, width: box.width, height: under.y - above.y - 3)
            grounds.append(runs(row).contains { $0.runs.contains { (20..<100).contains($0.width) } })
        }
        return (seen, across, down, grounds)
    }

    /// Looks at the two tables of testATableIsDrawnAsAGrid as drawn, in the line colour `line`
    /// and the words' own `ink`: the narrow one a grid of three rows of four cells, its words
    /// where they were aligned, a paragraph's room over and under it; the wide one no wider
    /// than its message, its long cell broken over lines, the time under it.
    private func tablesLook(_ kilns: XCUIElement, _ wide: XCUIElement, line: UInt32, ink: UInt32, _ when: String) {
        let box = kilns.frame
        let (seen, across, down, grounds) = tableSeen(in: box, line: line)
        let found = "across \(across), down \(down), in \(box)"
        guard across.count == 4, down.allSatisfy({ $0.count == 5 }) else {
            XCTFail("\(when): a grid of three rows of four cells, a line round each: \(found)")
            return
        }
        let (left, width) = (across[0].x, across[0].width)
        for rule in across {
            XCTAssertEqual(rule.x, left, accuracy: 0.5, "\(when): every line across begins at the table's edge: \(found)")
            XCTAssertEqual(rule.width, width, accuracy: 0.5, "\(when): and goes all the way across: \(found)")
        }
        for row in down {
            for (column, x) in row.enumerated() {
                XCTAssertEqual(x, down[0][column], accuracy: 0.5, "\(when): the columns in line: \(found)")
            }
        }
        XCTAssertEqual(down[0][0], left, accuracy: 0.5, "\(when): a line down the table's left: \(found)")
        XCTAssertEqual(down[0][4] + 1, left + width, accuracy: 0.5, "\(when): and down its right: \(found)")
        XCTAssertEqual(grounds, [false, true, false], "\(when): code's ground in the code's cell alone: \(found)")
        // Where the words of a cell stand in it: from the first of them to the end of the last.
        let xs = down[0]
        func cell(_ row: Int, _ column: Int) -> CGRect {
            CGRect(x: xs[column] + 1, y: across[row].y + 1, width: xs[column + 1] - xs[column] - 1, height: across[row + 1].y - across[row].y - 1)
        }
        func words(_ row: Int, _ column: Int) -> (from: CGFloat, to: CGFloat)? {
            let runs = seen.runs(of: rgb(ink))(cell(row, column)).flatMap(\.runs)
            guard let from = runs.map(\.x).min(), let to = runs.map({ $0.x + $0.width }).max() else { return nil }
            return (from, to)
        }
        for (row, column, what) in [(1, 0, "big"), (2, 0, "small")] {
            let at = (words(row, column)?.from ?? -100) - cell(row, column).minX
            XCTAssertTrue((7...11).contains(at), "\(when): \(what) at the start, \(at) from the cell's edge: \(found)")
        }
        for (row, column, what) in [(0, 0, "Kiln"), (0, 1, "Cone"), (1, 1, "six"), (2, 1, "ten")] {
            let middle = words(row, column).map { ($0.from + $0.to) / 2 } ?? -100
            XCTAssertEqual(middle, cell(row, column).midX, accuracy: 2, "\(when): \(what) in the middle: \(found)")
        }
        for (row, column, what) in [(0, 2, "Hours"), (1, 2, "12 h"), (2, 2, "9 h")] {
            let at = cell(row, column).maxX - (words(row, column)?.to ?? 1000)
            XCTAssertTrue((7...11).contains(at), "\(when): \(what) at the right, \(at) from the cell's edge: \(found)")
        }
        // The link: drawn, not in the words' own colour.
        XCTAssertNil(words(2, 3), "\(when): the link in a colour of its own: \(found)")
        let link = cell(2, 3)
        let ground = seen.at(Int((link.minX + 3) * seen.scale), Int((link.minY + 3) * seen.scale))
        var drawn = 0
        for y in Int(link.minY * seen.scale)..<Int(link.maxY * seen.scale) {
            for x in Int(link.minX * seen.scale)..<Int(link.maxX * seen.scale) where seen.at(x, y) != ground { drawn += 1 }
        }
        XCTAssertGreaterThan(drawn, 50, "\(when): the link's words drawn: \(found)")
        // A paragraph's room over the table and under it, from the words' letters.
        let over = seen.runs(of: rgb(ink))(CGRect(x: box.minX, y: box.minY, width: box.width, height: across[0].y - box.minY))
            .last { !$0.runs.isEmpty }?.y ?? -100
        let under = seen.runs(of: rgb(ink))(CGRect(x: box.minX, y: across[3].y + 1, width: box.width, height: box.maxY - across[3].y - 1))
            .first { !$0.runs.isEmpty }?.y ?? 1000
        XCTAssertTrue((14...30).contains(across[0].y - over), "\(when): room over the table, \(across[0].y - over): \(found)")
        XCTAssertTrue((14...30).contains(under - across[3].y), "\(when): room under the table, \(under - across[3].y): \(found)")

        let wideBox = wide.frame
        let (_, wideAcross, _, _) = tableSeen(in: wideBox, line: line)
        let wideFound = "across \(wideAcross), in \(wideBox)"
        guard wideAcross.count == 3 else {
            XCTFail("\(when): the wide table's three lines across, round its two rows: \(wideFound)")
            return
        }
        XCTAssertLessThanOrEqual(wideAcross[0].x + wideAcross[0].width, wideBox.maxX, "\(when): no wider than its message: \(wideFound)")
        XCTAssertLessThan(wideAcross[1].y - wideAcross[0].y, 40, "\(when): its headings on a line each: \(wideFound)")
        XCTAssertGreaterThan(wideAcross[2].y - wideAcross[1].y, 50, "\(when): its long cell broken over lines: \(wideFound)")
        XCTAssertGreaterThan(wideBox.maxY - wideAcross[2].y, 12, "\(when): the time under it: \(wideFound)")
    }

    /// A table in a message as on the web and Android (MessageTable.swift): a grid of its
    /// cells, each column as wide as its widest cell, a thin line of the line colour round
    /// every cell; a heading in the middle of its cell unless its writer aligned it, every
    /// cell's words as their writer aligned them (markdown's `:-:` and `--:`, which the core
    /// keeps as `align`); code and links in the cells as anywhere; the room of a paragraph
    /// over and under it. One wider than the message scrolls sideways inside it rather than
    /// squeezing its cells, and no cell is wider than the message: the words of a long one
    /// break. Read out as its words, in order. By day and by night.
    func testATableIsDrawnAsAGrid() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "ora\(run)"
        let ora = try await lab.register(me, "ora-secret-1", signedIn: true)
        let pim = try await lab.register("pim\(run)", "pim-secret-1", signedIn: true)
        let room = "Pots \(run)"
        let roomId = try await pim.createRoom(named: room, invite: [ora.userId])
        try await ora.join(roomId)
        // As a markdown table is sent (pulldown-cmark's alignment, in a style): some 40 points
        // narrower than a message's words may be on an iPhone.
        try await pim.send("The kilns:\n\n| Kiln | Cone | Hours | Log |\n|---|:-:|--:|---|\n| big | six | 12 h | `f(6)` |\n"
                           + "| small | ten | 9 h | [log](https://example.org/kilns) |\n\nThat is all.",
                           html: "<p>The kilns:</p>\n<table>\n<thead>\n<tr>\n<th>Kiln</th>\n<th style=\"text-align: center\">Cone</th>\n"
                           + "<th style=\"text-align: right\">Hours</th>\n<th>Log</th>\n</tr>\n</thead>\n<tbody>\n"
                           + "<tr>\n<td>big</td>\n<td style=\"text-align: center\">six</td>\n<td style=\"text-align: right\">12 h</td>\n"
                           + "<td><code>f(6)</code></td>\n</tr>\n<tr>\n<td>small</td>\n<td style=\"text-align: center\">ten</td>\n"
                           + "<td style=\"text-align: right\">9 h</td>\n<td><a href=\"https://example.org/kilns\">log</a></td>\n</tr>\n"
                           + "</tbody>\n</table>\n<p>That is all.</p>\n", to: roomId)
        let long = "Crawled where the glaze ran thick over the shoulder of the pot and pooled in the foot ring, a pity"
        try await pim.send("Glazes", html: "<table><tr><th>Glaze</th><th>Firing</th><th>Notes</th><th>Next</th></tr>"
                           + "<tr><td>glaze_blue_celadon_reduction</td><td>cone_nine_oxidation_slow</td><td>\(long)</td>"
                           + "<td>glaze_white_matte</td></tr></table>", to: roomId)

        signIn(lab, me, "ora-secret-1")
        let kilns = message("The kilns:")
        let wide = message("glaze_blue_celadon_reduction")
        tap(app.buttons["room \(room)"], until: kilns, "the conversation")
        // (Give the lines a moment to be drawn.)
        try await Task.sleep(for: .seconds(1))
        shot("table")
        guard wide.waitForExistence(timeout: 30) else {
            let said = app.descendants(matching: .any).matching(identifier: "message").allElementsBoundByIndex.map(\.label)
            XCTFail("the message with a wide table, read out with its cells: \(said)")
            return
        }
        // Read out as its words, in order, row by row.
        let said = kilns.label
        let places = ["The kilns:", "Kiln", "Cone", "Hours", "Log", "big", "six", "12 h", "f(6)", "small", "ten", "9 h",
                      "log", "That is all."].map { said.range(of: $0)?.lowerBound }
        XCTAssertFalse(places.contains(nil), "every cell read out: \(said)")
        XCTAssertEqual(places.compactMap { $0 }, places.compactMap { $0 }.sorted(), "in order: \(said)")
        tablesLook(kilns, wide, line: 0xD4D4D4, ink: 0x000000, "by day")

        // The wide one goes on out of sight, and a finger moves it sideways to its end.
        func lines() -> (across: [(y: CGFloat, x: CGFloat, width: CGFloat)], down: [[CGFloat]]) {
            let (_, across, down, _) = tableSeen(in: wide.frame, line: 0xD4D4D4)
            return (across, down)
        }
        let before = lines()
        guard before.across.count == 3, let end = before.across.first.map({ $0.x + $0.width }),
              let lastDown = before.down.last?.last else {
            XCTFail("the wide table's lines: \(before)")
            return
        }
        XCTAssertLessThan(lastDown + 1, end - 2, "the wide table goes on out of sight: \(before)")
        let middle = (before.across[1].y + before.across[2].y) / 2
        let screen = app.coordinate(withNormalizedOffset: .zero)
        var moved = false
        try await eventually("the wide table at its end, its last line down at the message's edge", seconds: 60) {
            screen.withOffset(CGVector(dx: wide.frame.maxX - 30, dy: middle))
                .press(forDuration: 0.05, thenDragTo: screen.withOffset(CGVector(dx: wide.frame.minX + 30, dy: middle)))
            let now = lines()
            if now.down != before.down { moved = true }
            return abs((now.down.last?.last ?? 0) + 1 - end) < 0.6
        }
        XCTAssertTrue(moved, "moved sideways by a finger")
        shot("table-scrolled")

        back()
        lookAs("Dark")
        tap(app.buttons["room \(room)"], until: kilns, "the conversation, by night")
        try await Task.sleep(for: .seconds(1))
        shot("table-dark")
        tablesLook(kilns, wide, line: 0x3A3A3A, ink: 0xFFFFFF, "by night")
    }

    /// A room's row in the list as on Android: its picture in the room's own colour, what is
    /// unread counted in a badge of the theme's colour, red where the user was named; the
    /// time grey. And the title over a conversation: how many are in the room, under its name.
    func testARoomsRowCountsWhatIsUnreadRedWhereTheUserWasNamed() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "eve\(run)"
        let eve = try await lab.register(me, "eve-secret-1", signedIn: true)
        let rod = try await lab.register("rod\(run)", "rod-secret-1", signedIn: true)
        let named = "Named \(run)"
        let plain = "Plain \(run)"
        let namedId = try await rod.createRoom(named: named, invite: [eve.userId])
        let plainId = try await rod.createRoom(named: plain, invite: [eve.userId])
        try await eve.join(namedId)
        try await eve.join(plainId)
        try await rod.send("the clay came", to: plainId)
        try await rod.send("and the glaze", to: plainId)
        try await rod.send("eve\(run): yours?", html: "<a href=\"https://matrix.to/#/\(eve.userId)\">eve\(run)</a>: yours?",
                           mentioning: [eve.userId], to: namedId)

        signIn(lab, me, "eve-secret-1")
        let plainRow = app.buttons["room \(plain)"]
        let namedRow = app.buttons["room \(named)"]
        let counted = { plainRow.exists && namedRow.exists && plainRow.label.contains(" unread") && namedRow.label.contains("1 unread") }
        for _ in 0..<120 where !counted() {
            notNowToSavingThePassword(seconds: 0)
            try await Task.sleep(for: .milliseconds(500))
        }
        shot("alike-rooms")
        XCTAssertTrue(counted(), "both rows, with what is unread: \(plainRow.label) | \(namedRow.label)")
        // The room's picture at the row's start, on the room's own lighter colour: some 40
        // points of it across the row's middle, beside its letter, within its first 80.
        let hue = hueGround(of: plainId, dark: false)
        try await eventually("the room's picture in its own colour") {
            self.count(hue, y: plainRow.frame.midY, from: plainRow.frame.minX, to: plainRow.frame.minX + 80) >= 8
        }
        // The badges: red (#BA1A1A) where Eve was named, the theme's gold (#7E570F) where not.
        try await eventually("the red badge where Eve was named") {
            self.showsColour(UIColor(red: 0xBA / 255.0, green: 0x1A / 255.0, blue: 0x1A / 255.0, alpha: 1), in: namedRow.frame, places: 4)
        }
        XCTAssertFalse(showsColour(UIColor(red: 0xBA / 255.0, green: 0x1A / 255.0, blue: 0x1A / 255.0, alpha: 1), in: plainRow.frame, places: 4),
                       "no red where she was not")
        XCTAssertTrue(showsColour(UIColor(red: 0x7E / 255.0, green: 0x57 / 255.0, blue: 0x0F / 255.0, alpha: 1), in: plainRow.frame, places: 4),
                      "the gold badge where she was not named")

        // Over the conversation: its name, and how many are in it.
        tap(plainRow, until: message("and the glaze"), "the conversation")
        let title = element("room-title")
        try await eventually("how many are in it, under the name") { title.label.contains("2 people") }
        shot("alike-title")
    }

    /// With the device's text large and the app's largest on top of it, the conversation
    /// keeps its shape: every message within the screen, one's own still on the right, the
    /// box and its buttons on the screen; the bar over it one row at an accessibility size,
    /// the room's name on one line in it and "More" beside it (the owner's choice,
    /// 2026-12-11: RoomTitle.swift, LargeTextBarTests). Kept as pictures, light and dark,
    /// and the room list before it.
    func testAtTheLargestTextAConversationKeepsItsShape() async throws {
        let lab = try Lab()
        let (me, room, _, _) = try await conversation(lab, Lab.run)
        app.launchArguments += ["-UIPreferredContentSizeCategoryName", "UICTContentSizeCategoryXXXL"]
        signIn(lab, me, "ada-secret-1")
        openSettings("appearance")
        let sizes = app.segmentedControls["text-size"]
        reach(sizes, "the sizes of text")
        sizes.buttons["Largest"].tap()
        closeAccount()
        // (An accessibility size, AX2: the rooms' names and the banner's words wrap
        // (LargeText.swift); the bar over a conversation stays one row.)
        shot("alike-largest-rooms")
        tap(app.buttons["room \(room)"], until: message("the last word"), "the conversation")
        let window = app.windows.firstMatch.frame
        let title = element("room-title")
        let bar = app.navigationBars.firstMatch.frame
        XCTAssertTrue(title.frame.minY >= bar.minY - 1 && title.frame.maxY <= bar.maxY + 1,
                      "the room's name in the bar's one row: \(title.frame), the bar \(bar)")
        XCTAssertTrue(title.label.contains(room), "the whole name, to VoiceOver: \(title.label)")
        XCTAssertTrue(app.buttons["room-more"].exists, "\"More\" beside it")
        XCTAssertFalse(element("title-band").exists, "no band under the bar")
        let last = message("the last word")
        try await eventually("Bo's last word within the screen") { last.frame.minX >= 0 && last.frame.maxX <= window.maxX }
        for id in ["attach", "emoji-button", "record"] {
            XCTAssertTrue(element(id).frame.minX >= 0 && element(id).frame.maxX <= window.maxX, "\(id) on the screen: \(element(id).frame)")
        }
        shot("alike-largest-bottom")
        let mine = message("Hi Bo, from Ada")
        for _ in 0..<8 where !(mine.exists && mine.isHittable) {
            app.windows.firstMatch.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.3))
                .press(forDuration: 0.1, thenDragTo: app.windows.firstMatch.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.6)))
        }
        XCTAssertTrue(mine.isHittable, "Ada's own message in sight")
        XCTAssertGreaterThan(mine.frame.minX, window.width * 0.2, "one's own still on the right: \(mine.frame)")
        XCTAssertLessThanOrEqual(mine.frame.maxX, window.maxX, "and within the screen: \(mine.frame)")
        shot("alike-largest-top")
        back()
        lookAs("Dark", chips: true)
        tap(app.buttons["room \(room)"], until: last, "the conversation, by night")
        shot("alike-largest-dark")
    }

    // The conversation in the theme's roles and its own (design step 9b), pictured in light,
    // dark and black as `step9b-<what>-<look>`, before and after.

    /// The app started again in `look` (light, dark or black), still signed in, at the room
    /// list; told `also` as well (GIFs from a stand-in for Giphy, a tone for the microphone).
    private func relaunch(in look: String, also: [String] = []) {
        app.terminate()
        app.launchArguments = ["--mute", "-brightness", look] + also
        app.launch()
        XCTAssertTrue(app.navigationBars.firstMatch.waitForExistence(timeout: 60), "the room list, in \(look)")
        // (The app opens again the conversation that was open: back to the list from it.)
        if app.buttons["room-title"].waitForExistence(timeout: 5) {
            back()
            _ = app.buttons["room-title"].waitForNonExistence(timeout: 10)
        }
    }

    /// Whether `message` stands whole between the bar over the conversation and the box.
    private func whole(_ message: XCUIElement) -> Bool {
        guard message.exists, message.isHittable else { return false }
        let top = app.navigationBars.firstMatch.frame.maxY + 8
        let foot = element("composer").frame.minY - 8
        return message.frame.minY > top && message.frame.maxY < foot
    }

    /// Pictures the screen as `name`, and so has it audited (Audit.swift), where `shown`, what
    /// the step is about, is on it; otherwise a failure, `what`, and no picture: a step gone
    /// wrong is not pictured and audited as a screen it is not.
    private func shot(_ name: String, showing shown: XCUIElement, _ what: String,
                      file: StaticString = #filePath, line: UInt = #line) {
        guard shown.exists else {
            XCTFail("\(what): not on the screen to picture as \(name)", file: file, line: line)
            return
        }
        shot(name)
    }

    /// Whether some point in `frame` is `colour` (0xRRGGBB), near as a picture of the screen
    /// shows it.
    private func shows(_ colour: UInt32, in frame: CGRect) -> Bool {
        let wanted = Colour(red: Int((colour >> 16) & 0xFF), green: Int((colour >> 8) & 0xFF), blue: Int(colour & 0xFF))
        return anyPixel(in: frame) { $0.near(wanted) }
    }

    /// Bo's cards at the foot of the conversation (`conversation`): a link's preview, which the
    /// lab proxy answers for (the lab's servers fetch no pages), a poll, a place shared that
    /// has no map yet, a voice message, and a word to cy last. Gives the proxy, if there is
    /// one, and its rule for the preview, to be taken away at the end.
    private func cards(_ bo: Someone, _ run: String, in roomId: String) async throws -> (proxy: String?, rule: [String: Any]?) {
        let proxy = labProxy()
        var rule: [String: Any]?
        if let proxy {
            rule = try await askProxy(proxy, "POST", "/_proxy/rules", [
                "action": "answer", "path": "/media/preview_url.*kiln\\.example\\.org",
                "json": ["og:title": "Cobalt glass, fired slowly", "og:description": "How a kiln cools without cracking the glaze.",
                         "og:site_name": "Kiln Notes"],
            ]) as? [String: Any]
        }
        try await bo.send("the notes are on https://kiln.example.org/glaze", to: roomId)
        try await bo.sendEvent("org.matrix.msc3381.poll.start", [
            "org.matrix.msc3381.poll.start": [
                "kind": "org.matrix.msc3381.poll.disclosed", "max_selections": 1,
                "question": ["org.matrix.msc1767.text": "Which day?"],
                "answers": [["id": "fri", "org.matrix.msc1767.text": "Friday"], ["id": "sat", "org.matrix.msc1767.text": "Saturday"]],
            ],
            "org.matrix.msc1767.text": "Which day?\n1. Friday\n2. Saturday",
        ], to: roomId)
        // Bo's place, shared as it changes, before the first place has come: no map yet.
        try await bo.setState("org.matrix.msc3672.beacon_info", key: bo.userId, [
            "description": "The kiln yard", "live": true, "timeout": 3_600_000,
            "org.matrix.msc3488.ts": Int(Date().timeIntervalSince1970 * 1000), "org.matrix.msc3488.asset": ["type": "m.self"],
        ], in: roomId)
        _ = try await bo.sendVoice(Data("OggS".utf8) + Data(repeating: 0, count: 64), millis: 4200,
                                   loudness: [80, 300, 620, 900, 410, 700, 1000, 520, 260, 640, 880, 300, 120, 450, 760, 330], to: roomId)
        let cy = "@cy\(run):\(bo.server)"
        try await bo.send("cy\(run): the kiln is yours", html: "<a href=\"https://matrix.to/#/\(cy)\">cy\(run)</a>: the kiln is yours",
                          mentioning: [cy], to: roomId)
        return (proxy, rule)
    }

    /// The conversation's messages and cards in each look: the grounds, a pill that names the
    /// reader on the theme's error colour and one that names someone else on its primary,
    /// reactions, a thread, code, a quote, a picture, a file and who read it; a link's preview,
    /// a poll, a place shared that has no map yet, a voice message; and every emoji for a
    /// reaction, a word over the conversation's foot, a thread and the room's threads.
    func testTheConversationsMessagesAndCardsInEachLook() async throws {
        // (Every look pictured, even where something before it was not as it should be.)
        continueAfterFailure = true
        let lab = try Lab()
        let run = Lab.run
        let (me, room, bo, roomId) = try await conversation(lab, run)
        let (proxy, rule) = try await cards(bo, run, in: roomId)

        signIn(proxy.map { Lab(through: $0) } ?? lab, me, "ada-secret-1")
        // Whatever the server says of previews: the lab Synapse says it makes none.
        if let proxy { try await previewsSaid(proxy, for: me, nil) }
        let row = app.buttons["room \(room)"]
        XCTAssertTrue(row.waitForExistence(timeout: 60), "the room, in the list")
        let latest = message("the kiln is yours")
        let mention = message("look at this")
        // (Bo's second message: his first is in the words of Ada's answer to it as well.)
        let second = message("a second one in the same run")
        for look in ["light", "dark", "black"] {
            relaunch(in: look)
            tap(row, until: latest, "\(look): the conversation")
            // At its foot, its cards.
            if proxy != nil { XCTAssertTrue(element("link-card").waitForExistence(timeout: 30), "\(look): the link's preview") }
            XCTAssertTrue(element("voice-bars").waitForExistence(timeout: 30), "\(look): the voice message")
            settle()
            shot("step9b-conversation-cards-\(look)")

            // Further up, its messages: Bo's mention of Ada, her pill on the theme's error colour
            // (iOS's system red until step 9b).
            for _ in 0..<10 where !whole(mention) { goBack(by: 0.3, times: 1) }
            settle()
            shot("step9b-conversation-\(look)")
            XCTAssertTrue(shows(look == "light" ? 0xBA1A1A : 0xFFB4AB, in: mention.frame),
                          "\(look): the pill that names the reader, on the theme's error colour")
            for _ in 0..<10 where !whole(second) { goBack(by: 0.3, times: 1) }
            // (Drawn, it is in the accessibility tree as well, where VoiceOver reaches it:
            // `testAConversationOpenedAgainHasEveryRowInItsTree`. Not there, the rest of the
            // look would be about a message that cannot be pressed: on to the next look.)
            guard second.exists else {
                NSLog("smaltino-test: %@: Bo's second message missing from the tree", look)
                XCTFail("\(look): Bo's second message, at the top, in the accessibility tree")
                continue
            }
            settle()
            shot("step9b-conversation-top-\(look)")

            // Every emoji for a reaction, from what can be done with Bo's second message; away
            // again without one, drawn down by its top edge, over its search, where no emoji
            // is: a touch on one, or a drag of a few points (which iOS takes for a touch),
            // chooses it, and closes the picker and what can be done with the message under it.
            // Pictured only while it is open; put away, what can be done with the message is
            // still there, and later the same reactions are in sight as before, or the look's
            // steps end there: a drag in it chose one, and the steps after it went on from
            // another screen than the one they were about.
            let window = app.windows.firstMatch
            let reactions = app.descendants(matching: .any).matching(identifier: "reaction")
            /// The reactions in sight, by what they say.
            func given() -> [String] {
                reactions.allElementsBoundByIndex.filter { $0.frame.intersects(window.frame) }.map(\.label).sorted()
            }
            let before = given()
            // (Pressed on its words, at its top: the thread under it is a button in its frame,
            // which a long press there opened as well when it was let go, and the steps after
            // it were pictured over the thread instead of the conversation.)
            let words = second.coordinate(withNormalizedOffset: CGVector(dx: 0.3, dy: 0)).withOffset(CGVector(dx: 0, dy: 16))
            for _ in 0..<3 where !element("react-more").exists {
                notNowToSavingThePassword(seconds: 0)
                words.press(forDuration: 1)
                _ = element("react-more").waitForExistence(timeout: 8)
            }
            XCTAssertTrue(element("react-more").waitForExistence(timeout: 10), "\(look): what can be done with Bo's message")
            tap(element("react-more"), until: element("emoji-search"), "\(look): every emoji, for a reaction")
            settle()
            let picker = element("emoji-picker")
            shot("step9b-reaction-picker-\(look)", showing: picker, "\(look): every emoji, for a reaction")
            let corner = window.coordinate(withNormalizedOffset: .zero)
            for _ in 0..<2 where picker.exists {
                let sheet = picker.frame
                corner.withOffset(CGVector(dx: sheet.midX, dy: sheet.minY + 6))
                    .press(forDuration: 0.1, thenDragTo: corner.withOffset(CGVector(dx: sheet.midX, dy: window.frame.maxY - 8)))
                _ = picker.waitForNonExistence(timeout: 5)
            }
            guard picker.waitForNonExistence(timeout: 5) else {
                XCTFail("\(look): the picker of emoji, not put away")
                continue
            }
            guard element("action-permalink").waitForExistence(timeout: 5) else {
                try await Task.sleep(for: .seconds(1))
                XCTFail("\(look): what can be done with Bo's message, closed with the picker, as by an emoji chosen: "
                        + "reactions in sight \(given()), where there were \(before)")
                continue
            }
            // A word over the conversation's foot: a link to the message, copied.
            element("action-permalink").tap()
            let copied = showing("Link copied.")
            XCTAssertTrue(copied.waitForExistence(timeout: 30), "\(look): word that the link was copied")
            try await Task.sleep(for: .milliseconds(600))
            XCTAssertFalse(element("thread-title").exists, "\(look): the word over the conversation, not over its thread")
            shot("step9b-toast-\(look)", showing: copied, "\(look): word that the link was copied")
            XCTAssertEqual(given(), before, "\(look): the reactions in sight, as before the picker: none given")

            // The thread under Bo's second message, and the room's threads.
            tap(element("thread-under"), until: element("thread-title"), "\(look): the thread")
            XCTAssertTrue(message("in the thread").waitForExistence(timeout: 30), "\(look): what was said in it")
            settle()
            shot("step9b-thread-\(look)", showing: element("thread-title"), "\(look): the thread")
            back()
            touch(app.buttons["room-title"], until: element("threads-row"), "\(look): the room's info")
            touch(element("threads-row"), until: element("room-thread"), "\(look): the room's threads")
            settle()
            shot("step9b-threads-\(look)", showing: element("room-thread"), "\(look): the room's threads")
        }
        if let proxy, let id = rule?["id"] { _ = try await askProxy(proxy, "DELETE", "/_proxy/rules/\(id)") }
    }

    /// A conversation opened again, after the app started anew, has every row in its
    /// accessibility tree once it has settled, where VoiceOver reaches it: up to its top,
    /// the line of who came and Bo's two messages too. In about one opening in six its first layout
    /// was cut short, and the rest of it came only as the tree was read, 1.6 seconds later:
    /// the conversation went past its end and back in that one pass, and the rows at the top
    /// of what was laid out, gone and back in it, were missing from the tree from then on,
    /// drawn as they were, scrolled away and back or not (`StackEnd`, 23 December 2026).
    /// Six times, twice in each look.
    func testAConversationOpenedAgainHasEveryRowInItsTree() async throws {
        continueAfterFailure = true
        let lab = try Lab()
        let run = Lab.run
        let (me, room, bo, roomId) = try await conversation(lab, run)
        let (proxy, rule) = try await cards(bo, run, in: roomId)
        signIn(proxy.map { Lab(through: $0) } ?? lab, me, "ada-secret-1")
        if let proxy { try await previewsSaid(proxy, for: me, nil) }
        let row = app.buttons["room \(room)"]
        XCTAssertTrue(row.waitForExistence(timeout: 60), "the room, in the list")
        let latest = message("the kiln is yours")
        let second = message("a second one in the same run")
        // (Bo's first message by its own row, which begins with his name: its words are in
        // Ada's answer to it as well.)
        let top: [(String, XCUIElement)] = [
            // (Who was invited and who joined, cy the last of them, stand in one line.)
            ("the line of who came", app.buttons["room-changes"].firstMatch),
            ("Bo's first message", app.descendants(matching: .any)
                .matching(NSPredicate(format: "identifier == 'message' AND label BEGINSWITH %@", "bo\(run), Hello from Bo")).firstMatch),
            ("Bo's second message", second),
        ]
        for (turn, look) in ["light", "dark", "black", "light", "dark", "black"].enumerated() {
            let opening = "opening \(turn + 1), \(look)"
            relaunch(in: look)
            tap(row, until: latest, "\(opening): the conversation")
            // Settled: its cards there, as in `testTheConversationsMessagesAndCardsInEachLook`.
            if proxy != nil { XCTAssertTrue(element("link-card").waitForExistence(timeout: 30), "\(opening): the link's preview") }
            XCTAssertTrue(element("voice-bars").waitForExistence(timeout: 30), "\(opening): the voice message")
            settle()
            for _ in 0..<10 where !whole(second) { goBack(by: 0.3, times: 1) }
            settle()
            for (what, shown) in top where !shown.exists {
                NSLog("smaltino-test: %@: %@ missing from the tree", opening, what)
                XCTFail("\(opening): \(what), at the top, in the accessibility tree")
            }
        }
        if let proxy, let id = rule?["id"] { _ = try await askProxy(proxy, "DELETE", "/_proxy/rules/\(id)") }
    }

    /// The box and what opens in its place in each look: the picker's stickers, emoji and
    /// GIFs; a sticker lying ready above the box; an answer begun, with the formatting bar and
    /// words written; the commands "/help" lists; a voice message being recorded; and one's
    /// own message the server would not take.
    func testTheBoxAndWhatOpensInItsPlaceInEachLook() async throws {
        continueAfterFailure = true
        let lab = try Lab()
        let run = Lab.run
        let me = "tess\(run)"
        let tess = try await lab.register(me, "tess-secret-1", signedIn: true)
        let ugo = try await lab.register("ugo\(run)", "ugo-secret-1", signedIn: true)
        let room = "Studio \(run)"
        let roomId = try await ugo.createRoom(named: room, invite: [tess.userId])
        try await tess.join(roomId)
        // Ugo, whose room it is, has a picture in its pack.
        let wave = try await ugo.uploadMedia(pngOf(.systemTeal, width: 64, height: 48), mime: "image/png", named: "wave.png")
        try await ugo.setState("im.ponies.room_emotes", [
            "pack": ["display_name": "Studio pack"],
            "images": ["wave": ["url": wave, "body": "a wave", "info": ["w": 64, "h": 48, "mimetype": "image/png"]]],
        ], in: roomId)
        try await ugo.send("how do I fire it?", to: roomId)

        // (GIFs from a stand-in for Giphy, and a tone for the microphone the Mac has not.)
        let also = ["--giphy-stand-in", "--no-microphone"]
        app.launchArguments += also
        // (Through the lab proxy, where there is one: for the message the server would not take.)
        let proxy = labProxy()
        signIn(proxy.map { Lab(through: $0) } ?? lab, me, "tess-secret-1")
        let row = app.buttons["room \(room)"]
        XCTAssertTrue(row.waitForExistence(timeout: 60), "the room, in the list")
        let asked = message("how do I fire it?")
        let composer = element("composer")
        /// Empties the box.
        func clear() {
            let typed = composer.value as? String ?? ""
            guard !typed.isEmpty else { return }
            composer.tap()
            composer.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: typed.count + 2))
        }
        for look in ["light", "dark", "black"] {
            relaunch(in: look, also: also)
            tap(row, until: asked, "\(look): the conversation")

            // The picker in the keyboard's place: stickers, emoji, GIFs.
            tap(element("emoji-button"), until: element("tab-Stickers"), "\(look): the picker's tabs")
            element("tab-Stickers").tap()
            let sticker = app.buttons.matching(NSPredicate(format: "identifier == 'sticker' AND label == 'a wave'")).firstMatch
            XCTAssertTrue(sticker.waitForExistence(timeout: 30), "\(look): the room's sticker")
            settle()
            shot("step9b-picker-stickers-\(look)")
            element("tab-Emoji").tap()
            XCTAssertTrue(element("emoji-search").waitForExistence(timeout: 10), "\(look): the emoji")
            settle()
            shot("step9b-picker-emoji-\(look)")
            if element("tab-GIFs").exists {
                element("tab-GIFs").tap()
                XCTAssertTrue(element("gif-search").waitForExistence(timeout: 10), "\(look): the GIFs")
                try await Task.sleep(for: .seconds(2))
                shot("step9b-picker-gifs-\(look)")
            }

            // A sticker chosen: it lies ready above the box.
            element("tab-Stickers").tap()
            XCTAssertTrue(sticker.waitForExistence(timeout: 30), "\(look): the sticker again")
            sticker.tap()
            let ready = element("picked-sticker")
            XCTAssertTrue(ready.waitForExistence(timeout: 10), "\(look): the sticker, ready above the box")
            settle()
            shot("step9b-box-ready-\(look)")
            app.buttons["Remove a wave"].tap()
            XCTAssertTrue(ready.waitForNonExistence(timeout: 10), "\(look): nothing ready any more")

            // An answer begun: the card of what is answered, the formatting bar, words written.
            press(asked, until: element("action-reply"), "\(look): what can be done with Ugo's question")
            element("action-reply").tap()
            XCTAssertTrue(element("drafting").waitForExistence(timeout: 10), "\(look): the card of what is answered")
            openAttachPanel(until: element("attach-formatting"), "\(look): the panel behind the plus")
            tap(element("attach-formatting"), until: element("format-bar"), "\(look): the formatting bar")
            composer.tap()
            composer.typeText("slowly, over a night")
            settle()
            shot("step9b-box-\(look)")
            element("format-close").tap()
            element("draft-cancel").tap()
            XCTAssertTrue(element("drafting").waitForNonExistence(timeout: 10), "\(look): the answer given up")
            clear()

            // What "/help" lists.
            composer.tap()
            composer.typeText("/help")
            app.buttons["send"].tap()
            XCTAssertTrue(element("command").waitForExistence(timeout: 15), "\(look): the commands")
            settle()
            shot("step9b-commands-\(look)")
            app.buttons["commands-close"].tap()
            XCTAssertTrue(element("command").waitForNonExistence(timeout: 10), "\(look): the commands, gone")
            clear()

            // A voice message being recorded, in the box's place.
            let record = app.buttons["record"]
            XCTAssertTrue(record.waitForExistence(timeout: 10), "\(look): the button that records")
            record.tap()
            let allow = XCUIApplication(bundleIdentifier: "com.apple.springboard").buttons["Allow"].firstMatch
            if allow.waitForExistence(timeout: 5) { allow.tap() }
            XCTAssertTrue(element("recording").waitForExistence(timeout: 20), "\(look): the recording")
            try await Task.sleep(for: .seconds(2))
            shot("step9b-recording-\(look)")
            app.buttons["record-cancel"].tap()
            XCTAssertTrue(record.waitForExistence(timeout: 10), "\(look): the box again")

            // One's own message the server would not take (the room stopped letting her
            // write while it was on its way: the box gives way to a line then), and then
            // given up, with the box back.
            guard let proxy else { continue }
            try await sayAsMuted("is the kiln on, \(look)?", through: proxy, as: me) { try await ugo.letWrite(from: 50, in: roomId) }
            XCTAssertTrue(element("not-sent").waitForExistence(timeout: 60), "\(look): said not to be sent")
            try await ugo.letWrite(from: 0, in: roomId)
            XCTAssertTrue(composer.waitForExistence(timeout: 30), "\(look): the box again")
            settle()
            shot("step9b-unsent-\(look)")
            app.buttons["send-delete"].tap()
            XCTAssertTrue(element("not-sent").waitForNonExistence(timeout: 30), "\(look): given up")
        }
    }

    /// Who is typing, and the ways about a conversation, in each look: the line at its foot,
    /// at the full strength of the quiet words (it was dimmed to 80%, 4.1:1 by day, until
    /// step 9b: Q4); the way up to what is new; going back, the day over what is in sight and
    /// the way down to the latest.
    func testTypingAndTheWaysAboutAConversationInEachLook() async throws {
        continueAfterFailure = true
        let lab = try Lab()
        let run = Lab.run
        let me = "zoe\(run)"
        let zoe = try await lab.register(me, "zoe-secret-1", signedIn: true)
        let yke = try await lab.register("yke\(run)", "yke-secret-1", signedIn: true)
        let room = "Busy \(run)"
        let roomId = try await yke.createRoom(named: room, invite: [zoe.userId])
        try await zoe.join(roomId)
        var latest = ""
        for n in 1...30 { latest = try await yke.send("firing \(n) of thirty is booked", to: roomId) }

        signIn(lab, me, "zoe-secret-1")
        let row = app.buttons["room \(room)"]
        tap(row, until: message("firing 30 of thirty is booked"), "the conversation, read")
        back()
        try await eventually("where she left, at the server") { await zoe.leftAt(in: roomId) == latest }
        let typing = element("typing")
        for look in ["light", "dark", "black"] {
            // Much is said while she is away: back in the conversation, the way up to it.
            for n in 1...40 { latest = try await yke.send("news \(n) of forty, \(look)", to: roomId) }
            relaunch(in: look)
            tap(row, until: message("news 40 of forty, \(look)"), "\(look): the conversation, at its latest")
            XCTAssertTrue(element("jump-unread").waitForExistence(timeout: 30), "\(look): the way to what is new")
            try await yke.typing(true, in: roomId)
            XCTAssertTrue(typing.waitForExistence(timeout: 30), "\(look): Yke typing")
            try await Task.sleep(for: .milliseconds(800))
            shot("step9b-typing-and-jumps-\(look)")
            XCTAssertTrue(shows(look == "light" ? 0x5E5E5E : 0xB3B3B3, in: typing.frame),
                          "\(look): who is typing, in the quiet words' own colour at full strength")
            // Back further: the way down to the latest; moving, the day over what is in sight.
            let down = app.buttons["jump-latest"]
            goBack(by: 0.3, times: 2)
            XCTAssertTrue(down.waitForExistence(timeout: 10), "\(look): the way down to the latest")
            goBack(by: 0.1, times: 1)
            _ = element("day-chip").waitForExistence(timeout: 2)
            shot("step9b-day-and-latest-\(look)")
            try await yke.typing(false, in: roomId)
            if down.exists { down.tap() } else { goBack(by: -0.3, times: 6) }
            try await Task.sleep(for: .seconds(1))
            back()
            let seen = latest
            try await eventually("\(look): where she left, at the server") { await zoe.leftAt(in: roomId) == seen }
        }
    }

    /// The measures the three apps share in a conversation (design step 10, the sweep's
    /// section 0), as Android's ConversationLookTest measures them, where iOS's frames tell:
    /// reactions 8 apart; a poll's parts 8 apart, its answers 8 over and under their words; a
    /// thread under a message 4 over and under its line; a day's line 8 over and under its
    /// word; under one's own message the server would not take, "Try again" and "Delete" 24
    /// apart. A line of small words is measured by the poll's own (`poll-state`), drawn in
    /// the same type. Noted in sizes.txt beside the pictures.
    func testTheConversationKeepsTheMeasuresTheAppsShare() async throws {
        continueAfterFailure = true
        let lab = try Lab()
        let run = Lab.run
        let me = "uma\(run)"
        let uma = try await lab.register(me, "uma-secret-1", signedIn: true)
        let vic = try await lab.register("vic\(run)", "vic-secret-1", signedIn: true)
        let room = "Measures \(run)"
        let roomId = try await vic.createRoom(named: room, invite: [uma.userId])
        try await uma.join(roomId)
        let lit = try await vic.send("the kiln is lit", to: roomId)
        try await vic.react(to: lit, with: "👍", in: roomId)
        try await uma.react(to: lit, with: "🔥", in: roomId)
        try await vic.sendEvent("m.room.message", [
            "msgtype": "m.text", "body": "in its thread", "m.relates_to": ["rel_type": "m.thread", "event_id": lit],
        ], to: roomId)
        try await vic.sendEvent("org.matrix.msc3381.poll.start", [
            "org.matrix.msc3381.poll.start": [
                "kind": "org.matrix.msc3381.poll.disclosed", "max_selections": 1,
                "question": ["org.matrix.msc1767.text": "Which day?"],
                "answers": [["id": "fri", "org.matrix.msc1767.text": "Friday"], ["id": "sat", "org.matrix.msc1767.text": "Saturday"]],
            ],
            "org.matrix.msc1767.text": "Which day?\n1. Friday\n2. Saturday",
        ], to: roomId)

        // (Through the lab proxy, where there is one: for the message the server would not take.)
        let proxy = labProxy()
        signIn(proxy.map { Lab(through: $0) } ?? lab, me, "uma-secret-1")
        let state = element("poll-state")
        tap(app.buttons["room \(room)"], until: state, "the conversation")
        let question = element("poll-question-asked")
        let friday = app.buttons["vote Friday"]
        let saturday = app.buttons["vote Saturday"]
        let thread = element("thread-under")
        let reactions = app.buttons.matching(identifier: "reaction")
        try await eventually("both reactions and the thread under Vic's message") { reactions.count == 2 && thread.exists }
        still(state)
        settle()
        shot("step10-measures")
        /// Notes a measure, and asserts it.
        func measure(_ what: String, _ seen: CGFloat, _ wanted: CGFloat) {
            note("\(what): \(seen) (wanted \(wanted))")
            XCTAssertEqual(seen, wanted, accuracy: 0.5, what)
        }
        let line = state.frame.height

        // Reactions 8 apart (6 until step 10).
        let chips = reactions.allElementsBoundByIndex.map(\.frame).sorted { $0.minX < $1.minX }
        if chips.count == 2 { measure("between two reactions", chips[1].minX - chips[0].maxX, 8) }
        // A poll's parts 8 apart, its answers 8 over and under their words (6, and 10).
        measure("from the poll's question to its first answer", friday.frame.minY - question.frame.maxY, 8)
        measure("between the poll's answers", saturday.frame.minY - friday.frame.maxY, 8)
        measure("an answer over and under its words", friday.frame.height - question.frame.height, 2 * 8)
        // The thread under a message: its line, 4 over and under it (6).
        measure("the thread under a message, about its line", thread.frame.height - line, 2 * 4)

        // A day's line, 8 over and under its word (10).
        let day = app.buttons["day-line"]
        let title = element("room-title")
        for _ in 0..<6 where !(day.exists && day.isHittable && day.frame.minY > title.frame.maxY + 8) { goBack(by: 0.3, times: 1) }
        still(day)
        measure("a day's line about its word", day.frame.height - line, 2 * 8)
        shot("step10-measures-day")

        // One's own message the server would not take (the room stopped letting her write
        // while it was on its way): "Try again" and "Delete" 24 apart (20).
        guard let proxy else { return }
        try await sayAsMuted("is it hot yet?", through: proxy, as: me) { try await vic.letWrite(from: 50, in: roomId) }
        let again = app.buttons["send-again"]
        let delete = app.buttons["send-delete"]
        XCTAssertTrue(delete.waitForExistence(timeout: 60), "said not to be sent")
        // (The box back under it, as it stood before the room changed.)
        try await vic.letWrite(from: 0, in: roomId)
        XCTAssertTrue(element("composer").waitForExistence(timeout: 30), "the box again")
        still(delete)
        measure("between Try again and Delete", delete.frame.minX - again.frame.maxX, 24)
        shot("step10-measures-unsent")
        delete.tap()
        XCTAssertTrue(element("not-sent").waitForNonExistence(timeout: 30), "given up")
    }
}
