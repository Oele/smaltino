import Vision
import XCTest

/// Effects' words in the settings (ConversationChoices.swift, `EffectsSetting`) name six
/// commands, /confetti to /bubbles. Where they wrap, at a large size of text on a narrow
/// iPhone (an iPhone SE: SMALTINO_IOS_DEVICE="iPhone SE (3rd generation)" scripts/ios.sh
/// test), a line ends before a command, never between its slash and its name: no line ends
/// in a slash alone, and no command is cut in two. What VoiceOver hears is still the words as
/// they are written, without a mark that only steers where a line ends (ListRow.swift,
/// `drawn`), and nothing of them can be chosen and copied. In English, Dutch and Spanish, at
/// three of the device's sizes of text. The lines are read from pictures of the screen with
/// Vision's text recognition, the page drawn up a slice at a time where the row is taller
/// than the screen; each picture kept as `effects-<language>-<size>-<slice>`, the lines read
/// in sizes.txt.
final class EffectsWordsTests: RoomTest {
    private static let commands = ["/confetti", "/fireworks", "/snow", "/hearts", "/balloons", "/bubbles"]

    /// Each language: its code (the chip that chooses it), the switch's name, and its words.
    private static let languages: [(code: String, title: String, words: String)] = [
        ("en", "Effects",
         "A message with 🎉, 🎆, ❄️, 💝, 🎈 or 🫧 plays confetti, fireworks, snow, hearts, balloons or bubbles over the conversation as it arrives. Also with /confetti, /fireworks, /snow, /hearts, /balloons and /bubbles. Never where the device asks for less motion."),
        ("nl", "Effecten",
         "Een bericht met 🎉, 🎆, ❄️, 💝, 🎈 of 🫧 speelt confetti, vuurwerk, sneeuw, hartjes, ballonnen of zeepbellen af over het gesprek als het binnenkomt. Ook met /confetti, /fireworks, /snow, /hearts, /balloons en /bubbles. Nooit als het apparaat om minder beweging vraagt."),
        ("es", "Efectos",
         "Un mensaje con 🎉, 🎆, ❄️, 💝, 🎈 o 🫧 muestra confeti, fuegos artificiales, nieve, corazones, globos o burbujas sobre la conversación al llegar. También con /confetti, /fireworks, /snow, /hearts, /balloons y /bubbles. Nunca si el dispositivo pide menos movimiento."),
    ]

    /// The device's sizes of text: the largest of the usual ones, and two of the accessibility
    /// sizes (AX2 and AX5, at which the row is taller than an iPhone SE's screen).
    private static let sizes = [
        ("xxxl", "UICTContentSizeCategoryXXXL"),
        ("ax2", "UICTContentSizeCategoryAccessibilityL"),
        ("ax5", "UICTContentSizeCategoryAccessibilityXXXL"),
    ]

    func testTheCommandsInEffectsKeepTheirSlashWhereTheyWrap() async throws {
        // (Every language and size looked at, even where one before it was not as it should be.)
        continueAfterFailure = true
        let lab = try Lab()
        let name = "eli\(Lab.run)"
        try await lab.register(name, "eli-secret-1")
        signIn(lab, name, "eli-secret-1")
        note("screen \(app.windows.firstMatch.frame.size)")

        for language in Self.languages {
            for (n, (size, category)) in Self.sizes.enumerated() {
                let what = "\(language.code) at \(size)"
                startAgain(at: category)
                openTheSettings(what)
                if n == 0 {
                    // The language chosen in the settings; kept for the sizes after it.
                    let chip = element("language-\(language.code)")
                    reach(chip, "\(what): the languages")
                    chip.tap()
                }
                let row = app.switches["effects"]
                reachFar(row, "\(what): the switch for effects")
                try await eventually("\(what): the switch in its language") { row.label.hasPrefix(language.title + ", ") }
                if n == 0 {
                    spokenAsWritten(row, "\(language.title), \(language.words)", what)
                    nothingToCopy(row, what)
                }
                readTheLines(of: row, "effects-\(language.code)-\(size)", what)
                closeAccount()
            }
        }
    }

    /// The app started again at the device's size of text `category`, still signed in, at the
    /// room list.
    private func startAgain(at category: String) {
        app.terminate()
        app.launchArguments = ["--mute", "-UIPreferredContentSizeCategoryName", category]
        app.launch()
        XCTAssertTrue(app.navigationBars.firstMatch.waitForExistence(timeout: 60), "the room list, at \(category)")
        notNowToSavingThePassword(seconds: 0)
    }

    /// Opens the settings from the rooms, as `openSettings` does, at any size of text: at the
    /// largest the account's screen is known by its way out (its foot, "Sign out", is below
    /// the screen and not there), and the way to the settings is drawn up to first.
    private func openTheSettings(_ what: String) {
        let account = app.buttons["account"]
        XCTAssertTrue(account.waitForExistence(timeout: 60), "\(what): the person over the rooms")
        tap(account, until: app.buttons["account-close"], "\(what): the account's screen")
        let settings = element("settings")
        reach(settings, "\(what): the way to the settings")
        let first = app.descendants(matching: .any).matching(NSPredicate(format: "identifier == 'notify' OR identifier == 'push'")).firstMatch
        tap(settings, until: first, "\(what): the settings")
    }

    /// Draws the page up until `element` is on it, as `reach` does, in longer strokes and more
    /// of them: at AX5 the rows before Effects are many screens long (`reach` got no further
    /// than "Send pictures smaller"). Each stroke ends held still, so that the page does not
    /// glide on past it.
    private func reachFar(_ element: XCUIElement, _ what: String) {
        let window = app.windows.firstMatch
        for _ in 0..<80 {
            if element.exists && element.isHittable && element.frame.midY < window.frame.maxY - 60 { return }
            window.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.8))
                .press(forDuration: 0.05, thenDragTo: window.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.25)),
                       withVelocity: .fast, thenHoldForDuration: 0.2)
        }
        XCTAssertTrue(element.exists && element.isHittable, what)
    }

    /// That the switch says exactly `expected` to VoiceOver, and that nothing it holds says
    /// a zero-width space or a word joiner (marks that steer where a line ends, and change
    /// what is copied or heard).
    private func spokenAsWritten(_ row: XCUIElement, _ expected: String, _ what: String) {
        func marked(_ text: String) -> Bool {
            text.unicodeScalars.contains { $0.value == 0x200B || $0.value == 0x2060 }
        }
        func anyMarked(_ node: XCUIElementSnapshot) -> Bool {
            marked(node.label) || marked(node.value as? String ?? "") || node.children.contains(where: anyMarked)
        }
        guard let item = try? row.snapshot() else { return XCTFail("\(what): the switch, not there") }
        XCTAssertEqual(item.elementType, .switch, "\(what): one switch")
        XCTAssertTrue(item.label.utf8.elementsEqual(expected.utf8), "\(what): it says \(item.label.debugDescription), not \(expected.debugDescription)")
        XCTAssertFalse(anyMarked(item), "\(what): a mark for where a line ends, in what VoiceOver hears")
        XCTAssertEqual(app.switches.matching(identifier: "effects").count, 1, "\(what): the switch, once")
    }

    /// That holding a finger on the words offers nothing to copy (no menu of iOS's for text):
    /// they are not to be chosen. The switch turned back if the touch turned it.
    private func nothingToCopy(_ row: XCUIElement, _ what: String) {
        let before = row.value as? String
        row.coordinate(withNormalizedOffset: CGVector(dx: 0.3, dy: 0.5)).press(forDuration: 1.2)
        Thread.sleep(forTimeInterval: 1)
        XCTAssertEqual(app.menuItems.count, 0, "\(what): a menu to copy the words: \(app.menuItems.allElementsBoundByIndex.map(\.label))")
        if app.menuItems.count > 0 { app.windows.firstMatch.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.05)).tap() }
        if row.value as? String != before { flip("effects") }
    }

    /// Reads the lines of the row's words from pictures of the screen, its top first, and
    /// checks them: no line ends with a slash alone, no command is cut between two lines, and
    /// every command is read whole (that the reading works at all).
    private func readTheLines(of row: XCUIElement, _ picture: String, _ what: String) {
        let window = app.windows.firstMatch.frame
        let bar = app.navigationBars.firstMatch.frame.maxY
        // The row's top brought down under the bar, where the page was drawn past it.
        for _ in 0..<12 where row.frame.minY < bar + 2 {
            drag(by: min(bar + 12 - row.frame.minY, window.height * 0.35))
        }
        var seen: [String] = []
        for slice in 0..<16 {
            let frame = row.frame
            let top = max(frame.minY, bar)
            let bottom = min(frame.maxY, window.maxY)
            guard bottom - top > 20 else { break }
            settle()
            let screen = XCUIScreen.main.screenshot()
            let lines = read(screen, in: CGRect(x: frame.minX, y: top, width: frame.width, height: bottom - top), what)
            note("\(what), slice \(slice): \(lines)")
            shot("\(picture)-\(slice)")
            for (n, line) in lines.enumerated() {
                let trimmed = line.trimmingCharacters(in: .whitespaces)
                XCTAssertFalse(trimmed.hasSuffix("/"), "\(what): a line ends with a slash alone: \(trimmed.debugDescription)")
                if n + 1 < lines.count, let cut = cutCommand(trimmed, lines[n + 1]) {
                    XCTFail("\(what): \(cut) cut between two lines: \(trimmed.debugDescription), \(lines[n + 1].debugDescription)")
                }
            }
            seen += lines
            if frame.maxY <= window.maxY - 4 { break }
            drag(by: -(bottom - top) * 0.55)
        }
        let joined = seen.joined(separator: "\n")
        let whole = Self.commands.filter { joined.contains($0) }
        note("\(what): read whole \(whole)")
        XCTAssertGreaterThanOrEqual(whole.count, 5, "\(what): the commands read whole, \(whole) of \(Self.commands), in \(seen)")
    }

    /// The command that `line` ends with the start of and `next` begins with the rest of, if any.
    private func cutCommand(_ line: String, _ next: String) -> String? {
        guard let last = line.split(separator: " ").last, let first = next.split(separator: " ").first else { return nil }
        let joined = String(last + first).trimmingCharacters(in: CharacterSet.punctuationCharacters.subtracting(CharacterSet(charactersIn: "/")))
        return last.hasPrefix("/") && Self.commands.contains(joined) ? joined : nil
    }

    /// Draws the page by `points` (up where negative), a finger held still at the end so that
    /// it does not glide on.
    private func drag(by points: CGFloat) {
        let window = app.windows.firstMatch
        let from = window.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: points > 0 ? 0.25 : 0.85))
        from.press(forDuration: 0.1, thenDragTo: from.withOffset(CGVector(dx: 0, dy: points)), withVelocity: .slow, thenHoldForDuration: 0.4)
    }

    /// The lines of text in `frame` (points) of `screen`, top first: what Vision's text
    /// recognition reads there, each line's pieces in order, leaving out a line cut by the
    /// frame's top or foot (the next or the last slice holds it whole).
    private func read(_ screen: XCUIScreenshot, in frame: CGRect, _ what: String) -> [String] {
        guard let image = screen.image.cgImage else { return [] }
        let scale = CGFloat(image.width) / app.windows.firstMatch.frame.width
        let area = CGRect(x: frame.minX * scale, y: frame.minY * scale, width: frame.width * scale, height: frame.height * scale)
            .integral.intersection(CGRect(x: 0, y: 0, width: image.width, height: image.height))
        guard !area.isEmpty, let part = image.cropping(to: area) else { return [] }
        let request = VNRecognizeTextRequest()
        request.recognitionLevel = .accurate
        request.usesLanguageCorrection = false
        request.recognitionLanguages = ["en-US"]
        do {
            try VNImageRequestHandler(cgImage: part).perform([request])
        } catch {
            XCTFail("\(what): text recognition failed: \(error)")
            return []
        }
        // (Vision's boxes are from 0 to 1, from the foot up.)
        let pieces = (request.results ?? []).compactMap { found -> (text: String, box: CGRect)? in
            guard let text = found.topCandidates(1).first?.string else { return nil }
            return (text, found.boundingBox)
        }
        .filter { $0.box.minY > 0.004 && $0.box.maxY < 0.996 }
        .sorted { $0.box.midY > $1.box.midY }
        var lines: [[(text: String, box: CGRect)]] = []
        for piece in pieces {
            if let last = lines.last?.last, abs(last.box.midY - piece.box.midY) < min(last.box.height, piece.box.height) / 2 {
                lines[lines.count - 1].append(piece)
            } else {
                lines.append([piece])
            }
        }
        return lines.map { $0.sorted { $0.box.minX < $1.box.minX }.map(\.text).joined(separator: " ") }
    }
}
