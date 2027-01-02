import XCTest

// Accessibility, as Xcode's own audit tells it (`performAccessibilityAudit`): every screen the
// tests of how the app looks pass through is looked over where they keep a picture of it
// (`shot`), as the web's screens are by axe (web/e2e/screens.spec.ts, A11Y=1) and Android's
// by Google's checks (AppTest.kt). Those tests say so (`audited`); what the audit finds fails
// the test at its end, and is written beside the pictures as well: a11y/CLASS.TEST.tsv, one
// line for each finding (screen, kind, element, what is wrong, and at more length), and
// a11y/CLASS.TEST.passed.tsv, what was left out of account, with why; scripts/ios.sh fetches
// them with the pictures. SMALTINO_IOS_A11Y=off (scripts/ios.sh) leaves the audits out.
//
// Every kind of audit is asked for (`.all`): contrast, elements VoiceOver cannot find, touch
// targets (hit regions), names that say too little, traits, and the two of Dynamic Type: text
// that does not grow with the device's size of text, and text cut off at a larger size. Those
// two make the text larger for a moment, which moves what scrolls (a list keeps where it was
// scrolled to, in points, while what is in it grows and shrinks back), and the test's next
// steps with it: they look over the screen each test ends on, not every one it pictures.
//
// Left out of account (`passedOver`), each for its reason:
// - The page to sign in under the tests' labs of fields and chips, which are laid over it.
// - A finding that names no element (still there): nothing to weigh it by. Where it is text
//   the audit read in the picture, it has always been the page under a sheet or an alert,
//   which VoiceOver rightly leaves out. Text cut off whose element is gone can be words for
//   which a larger size of text puts other views in their place (an `if` on the size, a
//   `ViewThatFits` that picks another of its views): the audit read them at the usual size,
//   finds them gone at the larger ones it tries, and says they were cut off. Where XCTest
//   finds the same words again, in the new view, that is a finding (a room's name at the end
//   of LookAlikeTests, with its time and badge going under it so); where it does not, it is
//   passed over here. Keep the same views, in another layout (`AnyLayout`, ListRow.swift).
// - The letter of a picture (Avatar: its size and how it is cut off; its contrast counts), the
//   stand-in words of rows still coming (LoadingRows), emoji and drawings: hidden from
//   VoiceOver, or drawn at a picture's size; the "GIF" mark of the picker's tabs, drawn as the
//   other tabs' icons are.
// - Contrast, size of text and text cut off, where the element is not wholly on the screen
//   (cut off by its edge, under the keyboard, or under a bar or the box under a conversation,
//   where iOS fades the page out, or the card of a call that rings, laid over the page); contrast where it is switched off (WCAG asks nothing of
//   that), or where its words are 4.5:1 or more on their ground in the picture (the audit
//   measures the whole frame, lines and pictures in it too), or where nothing is drawn there.
// - Touch targets that are not controls (words, a spinner, a line of a conversation), and the
//   controls drawn smaller than `Touch.least` that are touched over that (`touchedOver`).
// - Names: iOS's keyboard's own keys and suggestions; a Matrix address, which is said as it
//   is written.
// - Size of text "partially unsupported": the bars cap their text (iOS's own, and the room's
//   name over a conversation: held, it is shown large); elsewhere the audit loses sight of
//   text that a larger size pushes off the screen: on the settings, the same text is flagged
//   near the screen's foot and not once scrolled up (what does not grow at all is still found).
// - Text cut off, where it is a field of one line (which scrolls its words sideways), or a
//   preview of what was said (`preview`: a room's last message, a thread, what a reply quotes),
//   which keeps three lines at the accessibility sizes on purpose (LargeText.swift): the whole
//   of it is a touch away. Everything else the design holds to a line or two wraps there
//   (docs/STYLE.md), and is failed on where it is cut short; but a banner's words
//   (`banner-words`). Those keep two lines below the accessibility sizes, as on Android and
//   the web, and the audit tries a larger usual size too: there "Their messages carry a
//   warning until you withdraw the verification or verify them again." needs three (it
//   passed with a limit of three; at AX1 to AX5 the states lab shows all of it). The room's
//   name in the bar over a conversation (or "Thread" over a thread), and the line under it:
//   one line at every size, the bar one row at the accessibility sizes too (the owner's
//   choice, 2026-12-11), cut short there on purpose; passed over only where the whole stays to
//   be had: the words found are not cut short themselves, and the title's label, which
//   VoiceOver reads, holds them (`barTitle`); held, it is shown large, and the room's info
//   shows the name whole (LargeTextBarTests). The same for the account's name in the bar
//   over the room list (AccountPicture.swift), which a long name fills at every size (at
//   240 points; the bar caps its text): passed over where the button's value, which
//   VoiceOver reads, is the whole name (`accountName`; RoomsLookTests). And a line of who
//   came and went in a conversation (NarrationLine, MessageLook.swift; known by the small
//   picture at its start, as an identifier on it made the app crash in a loop of layout
//   under the tests' queries), whose words have no limit of lines at any size: at AX5 the
//   audit finds such a line of two lines cut off, a user's ID on a line of its own ("You
//   invited", "adamxip9afi"; "bartxip9afi" and "carlxip9afi" every time, "corneliavanrijn"
//   not), and none of one or of three lines, where the pictures show them whole, also while
//   and after the audit tries its sizes; a line as wide as the conversation, one whose
//   height is fixed by its words, or one read by its label alone changed nothing (11
//   December 2026). ActionsLookTests'
//   `testAtTheLargestTextALongNameInTheConversationShowsWhole` measures that such a line
//   takes all its lines there.
//
// Never left to the contrast audit: an element just past the screen's top (`slivers`).
// iOS's contrast audit cuts each element's picture out of the screen's with a 330th of the
// screen's longer side around it, some 8 pixels (AccessibilityAudit's AXAuditScreenshotManager,
// `_boundsForRect:containerImageSize:timestamp:`, in the simulator's iOS 27.2), and reads its
// colours in rows a tenth of the picture's height apart, rounded (AXAuditContrastDetectionManager,
// `_topColorsForImageData:optimized:`): under 5 pixels high that step is 0, and it reads the
// same row for ever. Such a picture is that of an element 1.3 to 2.6 points past the edge, of
// which the screen holds only some of what is around it; what stands on the screen, if only a
// point of it, has 8 rows or more. (By the same sums the foot would do it too, but it has not:
// the emoji of a reaction's picker lie 1 point past it in every look, and the conversation
// scrolled through 5 points at a time put words 2.5 points past it, and those audits ended.
// What lies past the foot is left to the audit.) XCTest stops waiting after 15 seconds
// ("Audit failed to complete in time"), but the loop goes on in testmanagerd, a core of the
// Mac for each, until the simulator stops; and an audit again meets the same element. Wherever
// the tests have scrolled to, one lies there now and then: LookAlikeTests'
// step9b-conversation-light failed so again and again on asaroton on 2026-12-10, where the time
// and the last words of Ada's answer ended 2 to 3 points above the screen (the line above what
// is new, which that room has only on asaroton, put them there). So where one lies, the
// contrast audit is not asked for that screen, and that is written with what was passed over,
// with the element; every other kind is, and contrast is wherever none lies (as on that screen
// in the other looks, and on Synapse). (Moving what scrolls a few points first, which a slow
// drag of a finger does, was tried: in the picker of emoji for a reaction it chose one, and the
// test went on from another screen.)
//
// Awaiting a fix (written with what was passed over, beginning "awaiting a fix", not failed
// on):
// - Words with a mention's pill in them (a picture among the words, Formatted.swift) are found
//   cut off at a larger size, where the pictures at the largest (LookAlikeTests'
//   alike-largest-*) show them whole.

extension AppTest {
    /// Whether the audits run in this test: where its class asks for them (`audited`), not
    /// switched off, and in a simulator (a real iPhone's screen holds more than the app's).
    var auditing: Bool {
        audited && !Phone.here && ProcessInfo.processInfo.environment["SMALTINO_A11Y"] != "off"
    }

    /// The kinds of audit that change the size of text for a moment (see the top of this file).
    private static let sizing: XCUIAccessibilityAuditType = [.dynamicType, .textClipped]

    /// Looks over what is on screen now, of which `picture` was kept as `screen`: every kind
    /// of audit but those that change the size of text.
    func audit(_ screen: String, _ picture: XCUIScreenshot) {
        guard auditing else { return }
        audit(screen, picture, for: XCUIAccessibilityAuditType.all.subtracting(Self.sizing))
    }

    /// Check a known filled button even when XCTest reports no contrast issue.
    func checkPrimaryLabel(_ id: String, file: StaticString = #filePath, line: UInt = #line) {
        guard auditing else { return }
        let button = app.buttons[id]
        guard button.exists, button.isEnabled, button.isHittable else {
            XCTFail("Expected an active button: \(id)", file: file, line: line)
            return
        }
        let scene = AuditScene(app, XCUIScreen.main.screenshot())
        checkPrimaryLabel(id, frame: button.frame, in: scene, file: file, line: line)
    }

    /// Where visibility was checked, measure the same picture and frame.
    func checkPrimaryLabel(_ id: String, frame: CGRect, in scene: AuditScene,
                           file: StaticString = #filePath, line: UInt = #line) {
        guard let ratio = scene.buttonLabelContrast(in: frame) else {
            XCTFail("Could not measure the label of \(id)", file: file, line: line)
            return
        }
        note("\(id) label contrast \(String(format: "%.2f", ratio)):1")
        XCTAssertGreaterThanOrEqual(ratio, 4.5, id, file: file, line: line)
    }

    /// The answer at the foot of the conversations to send to (`send-to`, SendTo.swift) before
    /// one is chosen: there, saying `words`, out of reach to VoiceOver ("dimmed") and to the
    /// tests, and its words 4.5:1 or more on its ground in the picture (iOS's own faded look
    /// for a disabled filled button was 1.1:1 on white). Gives where it stands.
    @discardableResult
    func answerOutOfReach(_ words: String, _ what: String, file: StaticString = #filePath, line: UInt = #line) -> CGRect {
        let answer = app.buttons["send-to"]
        XCTAssertTrue(answer.waitForExistence(timeout: 10), "\(what): the answer at the foot", file: file, line: line)
        XCTAssertFalse(answer.isEnabled, "\(what): out of reach before a conversation is chosen", file: file, line: line)
        XCTAssertEqual(answer.label, words, "\(what): what it says", file: file, line: line)
        let frame = answer.frame
        let middle = frame.insetBy(dx: frame.width * 0.2, dy: frame.height * 0.25)
        let found = AuditScene(app, XCUIScreen.main.screenshot()).colours(in: middle, minimumPixels: 8)
        let said = found.map { String(format: "%.2f:1, #%06X on #%06X", $0.ratio, $0.ink, $0.ground) } ?? "nothing measured"
        note("\(what): \(words), out of reach, at \(frame): \(said)")
        XCTAssertGreaterThanOrEqual(found?.ratio ?? 0, 4.5, "\(what): \(words) readable while out of reach, \(said)", file: file, line: line)
        return frame
    }

    /// What VoiceOver says of what is on screen, element after element from where its focus
    /// is, until it says what `wanted` looks for (iOS 27's VoiceOver for tests, XCUIDevice's
    /// `voiceOverService`): all it said up to that, the last what was looked for; nil where it
    /// did not say it in `steps` moves, or VoiceOver could not be run here (both noted, with
    /// what it said). VoiceOver is off again after.
    func voiceOverSays(_ what: String, steps: Int = 40, until wanted: (String) -> Bool) -> [String]? {
        guard #available(iOS 27, *) else {
            note("VoiceOver for \(what): not before iOS 27")
            return nil
        }
        let voiceOver = XCUIDevice.shared.voiceOverService
        var said: [String] = []
        defer {
            if voiceOver.isEnabled { try? voiceOver.disable() }
            note("VoiceOver for \(what) said: \(said.joined(separator: " | "))")
        }
        do {
            if !voiceOver.isEnabled { try voiceOver.enable() }
            Thread.sleep(forTimeInterval: 1)
            let now = try voiceOver.currentSpeech().utterance
            said.append(now)
            if wanted(now) { return said }
            for _ in 0..<steps {
                let next = try voiceOver.moveForward().utterance
                said.append(next)
                if wanted(next) { return said }
            }
            note("VoiceOver for \(what): not said in \(steps) moves")
        } catch {
            note("VoiceOver for \(what) could not be run: \(error)")
        }
        return nil
    }

    /// Looks over the screen the test ended on for the size of its text, where the app is still
    /// up. (From `setUp`'s teardown block, before what was found is said.)
    func auditTheEnd() {
        guard auditing, app.state == .runningForeground else { return }
        audit("(end)", XCUIScreen.main.screenshot(), for: Self.sizing)
    }

    private func audit(_ screen: String, _ picture: XCUIScreenshot, for kinds: XCUIAccessibilityAuditType) {
        let scene = AuditScene(app, picture)
        var found: [String] = []
        var passed: [String] = []
        // (Not the contrast audit where something lies just past the screen's top: it would
        // never end. See the top of this file.)
        var kinds = kinds
        if kinds.contains(.contrast) {
            let thin = slivers()
            if !thin.isEmpty {
                kinds.remove(.contrast)
                passed += thin.map { sliver in
                    [screen, "contrast", Self.called(sliver.item), "not asked: \(sliver.rows) rows of it in the audit's picture"]
                        .joined(separator: "\t") + "\tiOS's contrast audit never ends on less than 5 (Audit.swift, `slivers`)"
                }
            }
        }
        // Once more where iOS gave up on the audit for time, which says nothing of the screen:
        // one slowed by load (a second suite on the Mac). (The time-outs of 2026-12-10 this was
        // first for were not: an element just past the screen's top, which it meets again; see
        // the top of this file.) Any other error, or that one twice, is a finding.
        // Keep findings already reported before a timeout, even if the retry succeeds.
        for attempt in 1...2 {
            do {
                try runAudit(screen, scene, for: kinds, &found, &passed)
                break
            } catch let error where attempt == 1 && error.localizedDescription.contains("failed to complete in time") {
                passed.append([screen, "audit", "-", "ran again: \(error.localizedDescription)"].joined(separator: "\t")
                    + "\tiOS gave up for time; nothing said of the screen")
            } catch {
                found.append([screen, "audit", "-", "did not run: \(error.localizedDescription)"].joined(separator: "\t"))
                break
            }
        }
        // (The same element can be found twice over by one kind of audit.)
        for line in found where !auditFound.contains(line) { auditFound.append(line) }
        for line in passed where !auditPassed.contains(line) { auditPassed.append(line) }
    }

    /// One audit of the screen as it stands, its issues sorted into `found` and `passed`.
    private func runAudit(_ screen: String, _ scene: AuditScene, for kinds: XCUIAccessibilityAuditType,
                          _ found: inout [String], _ passed: inout [String]) throws {
        var foundNow: [String] = []
        var passedNow: [String] = []
        defer {
            found += foundNow
            passed += passedNow
        }
        try app.performAccessibilityAudit(for: kinds) { issue in
            let item = issue.element.flatMap { try? $0.snapshot() }
            let line = [screen, issue.auditType.called, item.map(Self.called) ?? (issue.element == nil ? "-" : "(gone)"),
                        issue.compactDescription,
                        issue.detailedDescription.replacingOccurrences(of: "\n", with: " ")].joined(separator: "\t")
            if let why = scene.passedOver(issue, item) { passedNow.append(line + "\t" + why) } else { foundNow.append(line) }
            // (Kept back from XCTest, which would fail the test at once: all are said at its end.)
            return true
        }
    }

    /// The least the contrast audit's picture of an element may be high, in pixels, for the
    /// audit to end on it (see the top of this file): 5, and one more to be sure.
    private static let fewestRows: CGFloat = 6

    /// How many pixels the screen's longer side is, from a picture of it (XCUIScreen does not
    /// say how many a point is).
    private static let screenPixels: CGFloat = {
        let image = XCUIScreen.main.screenshot().image.cgImage
        return CGFloat(max(image?.width ?? 0, image?.height ?? 0))
    }()

    /// What the contrast audit would not end on: an element just past the screen's top, so
    /// near that the picture the audit cuts out for it (the element and a 330th of the
    /// screen's longer side around it, as far as the screen goes) is less than `fewestRows`
    /// high; with how many rows that is. (What stands on the screen, if only a point of it,
    /// always has more; past the foot, see the top of this file.)
    private func slivers() -> [(item: XCUIElementSnapshot, rows: Int)] {
        guard let root = try? app.snapshot() else { return [] }
        let screen = root.frame
        let longest = max(screen.width, screen.height)
        let scale = longest > 0 && Self.screenPixels > 0 ? Self.screenPixels / longest : 3
        let around = longest / 330
        var found: [(item: XCUIElementSnapshot, rows: Int)] = []
        func walk(_ item: XCUIElementSnapshot) {
            let cut = item.frame.insetBy(dx: -around, dy: -around).intersection(screen)
            if item.frame.width > 0, item.frame.height > 0, item.frame.maxY <= screen.minY, !cut.isNull,
               cut.width > 0, cut.height > 0, cut.height * scale < Self.fewestRows {
                found.append((item, Int((cut.height * scale).rounded(.up))))
            }
            item.children.forEach(walk)
        }
        walk(root)
        return found
    }

    /// An element as a line of the findings names it: its kind, its label, the name the
    /// tests know it by, and where it stands.
    private static func called(_ item: XCUIElementSnapshot) -> String {
        var parts = [item.elementType.called]
        if !item.label.isEmpty { parts.append("“\(item.label.prefix(60).replacing(/\s+/, with: " "))”") }
        if !item.identifier.isEmpty { parts.append("#\(item.identifier)") }
        let f = item.frame
        parts.append("at \(Int(f.minX)),\(Int(f.minY)) \(Int(f.width))×\(Int(f.height))")
        return parts.joined(separator: " ")
    }

    /// What the audits found during this test (`test`, as CLASS.TEST): written beside its
    /// pictures (what was passed over too, with why), and failed on. (Once the test is over:
    /// from `setUp`'s teardown block.)
    func auditsSaid(_ test: String) {
        guard auditing else { return }
        if let folder = ProcessInfo.processInfo.environment["SMALTINO_SHOTS"], !folder.isEmpty {
            let url = URL(fileURLWithPath: folder, isDirectory: true).appendingPathComponent("a11y")
            try? FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
            for (lines, name) in [(auditFound, "\(test).tsv"), (auditPassed, "\(test).passed.tsv")] where !lines.isEmpty {
                try? Data((lines.joined(separator: "\n") + "\n").utf8).write(to: url.appendingPathComponent(name))
            }
        }
        guard !auditFound.isEmpty else { return }
        let attachment = XCTAttachment(string: auditFound.joined(separator: "\n"))
        attachment.name = "a11y"
        attachment.lifetime = .keepAlways
        add(attachment)
        // (Said short: the longer account is in the file and the attachment.)
        let short = auditFound.map { $0.split(separator: "\t", omittingEmptySubsequences: false).prefix(4).joined(separator: "  ") }
        XCTFail("accessibility, \(auditFound.count) found:\n" + short.joined(separator: "\n"))
    }
}

/// What one audit is weighed against: the screen as it stood (its picture, the window, the
/// bars over it, the conversation's part of it), looked up once and only where a finding
/// asks for it.
@MainActor
final class AuditScene {
    private let app: XCUIApplication
    private let image: CGImage?
    private lazy var window: CGRect = app.windows.firstMatch.frame
    private lazy var scale: CGFloat = image.map { CGFloat($0.width) / max(window.width, 1) } ?? 1
    /// iOS's navigation bars.
    private lazy var navigation: [CGRect] = app.navigationBars.allElementsBoundByIndex.map(\.frame)
    /// The box under a conversation, where there is one.
    private lazy var box: XCUIElement = app.descendants(matching: .any)["composer-box"]
    /// The card of a call that rings, laid over the page (Ringing.swift), where there is one.
    private lazy var ring: XCUIElement = app.descendants(matching: .any)["ring"]
    /// Where the small pictures that begin the lines of who came and went in a conversation
    /// stand (NarrationLine, MessageLook.swift: a picture of 14 points, here its letter, which
    /// the tests' users have): a line is known by one at its start.
    private lazy var narrationPictures: [CGRect] = app.staticTexts.matching(identifier: "initial").allElementsBoundByIndex
        .map(\.frame).filter { abs($0.width - 14) < 1 && abs($0.height - 14) < 1 }

    /// Whether `frame` is that of a line of who came and went: its picture at its start.
    private func isNarration(_ frame: CGRect) -> Bool {
        narrationPictures.contains { abs($0.minX - frame.minX) < 1 && frame.minY <= $0.midY && $0.midY <= frame.maxY }
    }
    /// Where what the navigation bars hold stands (rather than what scrolled under them).
    private lazy var heldInNavigation: [CGRect] = Self.frames(in: app.navigationBars.allElementsBoundByIndex)
    /// Where what the bars hold stands: the navigation bars, the box under a conversation and
    /// the card of a call that rings.
    private lazy var held: [CGRect] = heldInNavigation + (box.exists ? Self.frames(in: [box]) : []) + heldInRing
    /// Where that card stands, and what it holds.
    private lazy var ringing: CGRect? = ring.exists ? ring.frame : nil
    private lazy var heldInRing: [CGRect] = ring.exists ? Self.frames(in: [ring]) : []
    /// The bars over the page (iOS's navigation bars, the box under a conversation, and the card of a call that rings, which at an accessibility size of text
    /// covers rows whole): what
    /// scrolls under one is cut off there; under a bar at the top, also all the way up to the
    /// screen's top, where iOS fades the page out.
    private lazy var bars: [(bar: CGRect, band: CGRect)] = {
        let window = self.window
        var bars = self.navigation
        if self.box.exists { bars.append(CGRect(x: window.minX, y: self.box.frame.minY, width: window.width, height: self.box.frame.height)) }
        if self.ring.exists { bars.append(self.ring.frame) }
        return bars.map { bar in
            (bar, bar.minY < 120 ? CGRect(x: bar.minX, y: window.minY, width: bar.width, height: bar.maxY - window.minY) : bar)
        }
    }()
    /// The keyboard, where it is up: with the edge of glass iOS draws over its top, which its
    /// frame leaves out (some 15 points).
    private lazy var keyboard: CGRect? = {
        let keyboard = self.app.keyboards.firstMatch
        guard keyboard.exists else { return nil }
        let frame = keyboard.frame
        return CGRect(x: frame.minX, y: frame.minY - 24, width: frame.width, height: frame.height + 24)
    }()

    init(_ app: XCUIApplication, _ picture: XCUIScreenshot) {
        self.app = app
        image = picture.image.cgImage
    }

    /// Why a finding is left out of account (see the top of Audit.swift), or nil where it is not.
    func passedOver(_ issue: XCUIAccessibilityAuditIssue, _ item: XCUIElementSnapshot?) -> String? {
        let kind = issue.auditType
        guard let item else {
            if kind == .elementDetection, issue.element == nil {
                return "text read in the picture, of no element: the page under a sheet or an alert, which VoiceOver leaves out"
            }
            return "names no element that is still there"
        }
        let label = item.label
        let words = label.contains { $0.isLetter || $0.isNumber }
        // The tests' labs of fields and chips are laid over the page to sign in (FieldsLab.swift),
        // whose name stays where the lab draws over it: no screen of the app.
        if label == "Smaltino", app.launchArguments.contains(where: { $0 == "--fields-lab" || $0 == "--choices-lab" }) {
            return "the page under the tests' lab of fields (FieldsLab.swift)"
        }
        // What it is drawn as, rather than what is wrong with it.
        if [.contrast, .textClipped, .dynamicType].contains(kind) {
            if item.identifier == "initial", kind != .contrast {
                return "the letter of a picture (Avatar): sized with it, hidden from VoiceOver"
            }
            if !label.isEmpty, label.unicodeScalars.allSatisfy({ $0.value == 0x100BB7 || $0 == " " }) {
                return "stand-in words of rows still coming (LoadingRows): hidden from VoiceOver"
            }
            if !label.isEmpty, !words { return "emoji or a drawing: its own colours, drawn at a picture's size" }
            if item.elementType == .button, label == "GIF", item.identifier.isEmpty, kind != .contrast {
                return "the GIF tab's mark (ComposerPicker.swift): drawn as the other tabs' icons are"
            }
            if !inSight(item.frame) { return "not wholly on the screen: cut off by its edge, a bar or the keyboard" }
        }
        switch kind {
        case .dynamicType where issue.compactDescription.localizedCaseInsensitiveContains("partially"):
            if Self.matches(item.frame, heldInNavigation) {
                return "in a bar, which caps the size of its text (held, the room's name is shown large)"
            }
            return "grows, partly out of the audit's sight: a larger size pushes it off the screen"
        case .contrast:
            if !item.isEnabled { return "switched off" }
            // A rounded button includes the page behind its corners. That colour can
            // pass against the fill even when the words at the centre fail. A flat
            // centre (for instance between two lines) says nothing about the words.
            if item.elementType == .button, words, let centre = buttonLabelContrast(in: item.frame),
               centre >= 1.2, centre < 4.5 { return nil }
            if let (ratio, _) = contrast(in: item.frame) {
                let said = String(format: "%.1f", ratio)
                if ratio >= 4.5 { return "its ink is \(said):1 on its ground in the picture" }
                if ratio < 1.2 { return "nothing is drawn where it stands in the picture" }
            }
        case .textClipped:
            if [.textField, .secureTextField, .searchField, .textView].contains(item.elementType) {
                return "a field of one line, which scrolls its words sideways"
            }
            if item.identifier == "preview" {
                return "a preview of what was said: three lines at the accessibility sizes (LargeText.swift), the whole a touch away"
            }
            if item.identifier == "pinned-words" {
                return "what a pinned message says, in the bar over a conversation (PinnedPage.swift): one line, two at the accessibility sizes, as on Android and the web; whole to VoiceOver in the bar's label, the message a touch away"
            }
            if isNarration(item.frame) {
                return "a line of who came and went: no limit of lines at any size (MessageLook.swift), found cut off at AX5 where the pictures show it whole; its lines measured by ActionsLookTests"
            }
            if let title = barTitle(holding: item) {
                return "the name in the bar over a conversation, cut short on purpose: one line at every size, the bar one row (RoomTitle.swift); "
                    + "whole to VoiceOver in \(title.identifier)'s label (“\(title.label.prefix(60))”), held shown large, whole in the room's info (LargeTextBarTests)"
            }
            if let account = accountName(holding: item) {
                return "the account's name in the bar over the room list, cut short on purpose: one line, the bar one row (AccountPicture.swift); "
                    + "whole to VoiceOver as \(account.identifier)'s value (“\((account.value as? String ?? "").prefix(60))”), held shown large (RoomsLookTests)"
            }
            if item.identifier == "banner-words" {
                return "a banner's words: two lines below the accessibility sizes, as on Android and the web, which a long one fills at the larger usual size the audit also tries; whole at those sizes (LargeText.swift)"
            }
            if label.contains("\u{00A0}") {
                return "awaiting a fix: words with a mention's pill, a picture among them (Formatted.swift), found cut off where the pictures show them whole"
            }
        case .hitRegion:
            if [.other, .staticText, .activityIndicator, .image].contains(item.elementType) {
                return "not a control: words, a spinner, or a line of a conversation"
            }
            if let how = Self.touchedOver.first(where: { Self.names(item.identifier, $0.name) })?.how {
                return "drawn smaller, touched over 44 points: \(how)"
            }
        case .sufficientElementDescription:
            if let keyboard, keyboard.contains(item.frame) { return "iOS's keyboard's own" }
            if issue.detailedDescription.contains("TUIPredictionViewCell") { return "iOS's keyboard's suggestions" }
            if label.wholeMatch(of: #/@[^:\s]+:\S+/#) != nil { return "an address, shown and said as it is" }
            if item.identifier == "room-address-server" { return "the server's part of a new room's address, shown and said as it is" }
        default:
            break
        }
        return nil
    }

    /// The title of a conversation or a thread in the bar over it (RoomTitle.swift, ThreadView.swift)
    /// that `item` is, or whose words it is: there the name is cut short on one line on purpose,
    /// the bar one row at every size of text. Only where its whole stays to be had: `item`'s
    /// words are not themselves cut short (no ellipsis), and the title's label, which VoiceOver
    /// reads, holds them. Nil where that is not so, or where `item` is something else.
    private func barTitle(holding item: XCUIElementSnapshot) -> XCUIElement? {
        guard Self.matches(item.frame, heldInNavigation) else { return nil }
        let words = item.label.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !words.isEmpty, !words.hasSuffix("…"), !words.hasSuffix("...") else { return nil }
        for id in ["room-title", "thread-title"] {
            let title = app.navigationBars.descendants(matching: .any).matching(identifier: id).firstMatch
            guard title.exists, title.frame.insetBy(dx: -1, dy: -1).contains(item.frame), title.label.contains(words) else { continue }
            return title
        }
        return nil
    }

    /// The way to the account over the room list (AccountPicture.swift) whose name `item` is:
    /// there the name is cut short on one line on purpose where it is long, as a room's name
    /// in the bar over a conversation is (`barTitle`). Only where its whole stays to be had:
    /// `item`'s words are not themselves cut short (no ellipsis), and are the button's value,
    /// which VoiceOver reads. Nil where that is not so, or where `item` is something else.
    private func accountName(holding item: XCUIElementSnapshot) -> XCUIElement? {
        guard Self.matches(item.frame, heldInNavigation) else { return nil }
        let words = item.label.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !words.isEmpty, !words.hasSuffix("…"), !words.hasSuffix("...") else { return nil }
        let account = app.navigationBars.buttons.matching(identifier: "account").firstMatch
        guard account.exists, account.frame.insetBy(dx: -1, dy: -1).contains(item.frame),
              (account.value as? String)?.trimmingCharacters(in: .whitespacesAndNewlines) == words else { return nil }
        return account
    }

    /// Whether `identifier` is `name`; or begins with it, where that ends in a space or "-";
    /// or ends with it, where that begins with "-".
    private static func names(_ identifier: String, _ name: String) -> Bool {
        if name.hasPrefix("-") { return identifier.hasSuffix(name) }
        return name.hasSuffix(" ") || name.hasSuffix("-") ? identifier.hasPrefix(name) : identifier == name
    }

    /// The controls drawn smaller than `Touch.least` and touched over at least that, by the
    /// names the tests know them by (or how those begin), and how. The audit weighs the frame
    /// VoiceOver has, which `touchArea()` (ios/Smaltino/Tokens.swift) leaves as drawn.
    private static let touchedOver: [(name: String, how: String)] = [
        // A banner's actions (Banner.swift): the lab's, the room list's notices, choosing
        // messages, who asks to join.
        ("lab-", "a banner's action (touchArea)"),
        ("notice ", "a banner's action (touchArea)"),
        ("dismiss ", "a banner's action (touchArea)"),
        ("choosing-cancel", "a banner's action (touchArea)"),
        ("join-requests-view", "a banner's action (touchArea)"),
        // (Over the settings' list: LookTests touches the first above its words.)
        ("settings-advice-act", "a banner's action (touchArea)"),
        ("settings-silent-act", "a banner's action (touchArea)"),
        // A message that was not sent (Unsent.swift), an invitation (RoomsView.swift, Invitation.swift), who
        // asks to join (Knocking.swift), the stickers' packs (ComposerPicker.swift).
        ("send-again", "touchArea"),
        ("send-delete", "touchArea"),
        ("invitation-more ", "touchArea"),
        ("invitation-decline", "touchArea"),
        ("invitation-decline-ignore", "touchArea"),
        ("refuse", "touchArea"),
        ("add-openmoji", "touchArea"),
        ("pack-everywhere", "touchArea"),
        ("stickers-from-signal", "touchArea"),
        // Unpinning (PinnedPage.swift), a file's way to its message (RoomFilesPage.swift), the
        // room's picture (RoomInfo.swift).
        ("pinned-unpin", "touchArea"),
        ("file-in-conversation", "touchArea"),
        ("change-picture", "touchArea"),
        // The line that stands for several changes of the room (RoomChanges.swift).
        ("room-changes", "touchArea"),
        ("room-changes-open", "touchArea"),
        // The cross that empties a search ("search-clear", "<id>-clear"), or takes a file or a
        // person away (Fields.swift, Attachments.swift, NewChat.swift).
        ("-clear", "touchArea"),
        ("xmark.circle.fill", "touchArea"),
        // The eye of a field that hides what is typed (Fields.swift); stopping ignoring someone
        // (IgnoredPeople.swift).
        ("-reveal", "touchArea"),
        ("unignore-", "touchArea"),
        // Fields in a form: the row about them (Fields.swift, Devices.swift).
        ("lock-new-code", "the row about it"),
        ("lock-new-code-again", "the row about it"),
        ("sign-out password", "the row about it"),
        // The box for words of one's own with a forward (SendTo.swift): ForwardWordsTests
        // touches it over its words and under them.
        ("forward-words", "the outline about it"),
    ]

    /// Whether `frame` stands wholly on the screen, clear of the bars over the page (half
    /// under one, where the page scrolls under it) and of the keyboard; and, where it is the
    /// bar's own, not under the card of a call that rings, which lies over that too.
    func inSight(_ frame: CGRect) -> Bool {
        window.insetBy(dx: -0.5, dy: -0.5).contains(frame) && !(keyboard?.intersects(frame) ?? false)
            && (Self.matches(frame, held) || !bars.contains { $0.band.intersects(frame) })
            && (Self.matches(frame, heldInRing) || !(ringing?.intersects(frame) ?? false))
    }

    /// Where `elements` and all they hold stand.
    private static func frames(in elements: [XCUIElement]) -> [CGRect] {
        var frames: [CGRect] = []
        func walk(_ item: XCUIElementSnapshot) {
            frames.append(item.frame)
            item.children.forEach(walk)
        }
        for element in elements {
            if let item = try? element.snapshot() { walk(item) }
        }
        return frames
    }

    /// Whether `frame` is one of `frames`, to the point.
    private static func matches(_ frame: CGRect, _ frames: [CGRect]) -> Bool {
        frames.contains { abs($0.minX - frame.minX) < 1 && abs($0.minY - frame.minY) < 1 && abs($0.width - frame.width) < 1 && abs($0.height - frame.height) < 1 }
    }

    /// Sample the middle 60% of the width and half the height, inside the rounded
    /// ends. Require at least eight pixels of ink to exclude isolated edge pixels.
    func buttonLabelContrast(in frame: CGRect) -> Double? {
        let middle = frame.insetBy(dx: frame.width * 0.2, dy: frame.height * 0.25)
        return contrast(in: middle, minimumPixels: 8)?.ratio
    }

    /// The contrast of the words in `frame` with their ground, as the picture of the screen
    /// has them: the ground the colour most of it has, the words (`ink`, 0xRRGGBB) the one
    /// furthest from that (WCAG's ratio of their luminances, 1 to 21). Nil where nothing of it
    /// is in the picture.
    func contrast(in frame: CGRect, minimumPixels: Int = 1) -> (ratio: Double, ink: UInt32)? {
        guard let bytes = pixels(in: frame) else { return nil }
        // (Counted in steps of 8 a channel, the middle of each: a ground that shades by a
        // point or two, as a bar's glass does, is one colour, not more than its words.)
        var counts: [UInt32: Int] = [:]
        for at in stride(from: 0, to: bytes.count, by: 4) {
            counts[Self.step(bytes, at), default: 0] += 1
        }
        guard let ground = counts.max(by: { $0.value < $1.value })?.key else { return nil }
        let under = Self.luminance(ground)
        return counts.filter { $0.value >= minimumPixels }.keys.map { colour in
            let over = Self.luminance(colour)
            return (ratio: (max(over, under) + 0.05) / (min(over, under) + 0.05), ink: colour)
        }.max { $0.ratio < $1.ratio }
    }

    /// The ground and the words in `frame`, found as `contrast(in:)` finds them, but each the
    /// mean of the picture's own pixels of its step rather than the step's middle, and their
    /// ratio of those: near 4.5:1 the middles can move a ratio by some hundredths (white on
    /// #986C25 is 4.66:1, its steps' middles 4.47:1). Nil where nothing of it is in the picture.
    func colours(in frame: CGRect, minimumPixels: Int = 1) -> (ground: UInt32, ink: UInt32, ratio: Double)? {
        guard let bytes = pixels(in: frame) else { return nil }
        var counts: [UInt32: Int] = [:], sums: [UInt32: (Int, Int, Int)] = [:]
        for at in stride(from: 0, to: bytes.count, by: 4) {
            let key = Self.step(bytes, at)
            counts[key, default: 0] += 1
            let sum = sums[key] ?? (0, 0, 0)
            sums[key] = (sum.0 + Int(bytes[at]), sum.1 + Int(bytes[at + 1]), sum.2 + Int(bytes[at + 2]))
        }
        func mean(_ key: UInt32) -> UInt32 {
            let (count, sum) = (counts[key] ?? 1, sums[key] ?? (0, 0, 0))
            let channel = { (total: Int) in UInt32((Double(total) / Double(count)).rounded()) }
            return channel(sum.0) << 16 | channel(sum.1) << 8 | channel(sum.2)
        }
        guard let ground = counts.max(by: { $0.value < $1.value }).map({ mean($0.key) }) else { return nil }
        return counts.filter { $0.value >= minimumPixels }.keys.map { key in
            let ink = mean(key)
            return (ground: ground, ink: ink, ratio: Self.ratio(ink, ground))
        }.max { $0.ratio < $1.ratio }
    }

    /// WCAG's contrast ratio of two colours 0xRRGGBB, 1 to 21.
    static func ratio(_ one: UInt32, _ other: UInt32) -> Double {
        let (a, b) = (luminance(one), luminance(other))
        return (max(a, b) + 0.05) / (min(a, b) + 0.05)
    }

    /// The pixels of the picture in `frame`, four bytes each (red, green, blue and one unused).
    private func pixels(in frame: CGRect) -> [UInt8]? {
        guard let image else { return nil }
        let pixels = CGRect(x: frame.minX * scale, y: frame.minY * scale, width: frame.width * scale, height: frame.height * scale)
            .integral.intersection(CGRect(x: 0, y: 0, width: image.width, height: image.height))
        guard !pixels.isEmpty, let part = image.cropping(to: pixels) else { return nil }
        let (width, height) = (part.width, part.height)
        var bytes = [UInt8](repeating: 0, count: width * height * 4)
        let drawn: Bool = bytes.withUnsafeMutableBytes { buffer in
            guard let context = CGContext(data: buffer.baseAddress, width: width, height: height, bitsPerComponent: 8,
                                          bytesPerRow: width * 4, space: CGColorSpaceCreateDeviceRGB(),
                                          bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue) else { return false }
            context.draw(part, in: CGRect(x: 0, y: 0, width: width, height: height))
            return true
        }
        return drawn ? bytes : nil
    }

    /// The step of 8 a channel, its middle, that the pixel at `at` falls in, as 0xRRGGBB.
    private static func step(_ bytes: [UInt8], _ at: Int) -> UInt32 {
        let step = { (value: UInt8) in UInt32(value & 0xF8 | 4) }
        return step(bytes[at]) << 16 | step(bytes[at + 1]) << 8 | step(bytes[at + 2])
    }

    /// The relative luminance of a colour 0xRRGGBB (WCAG 2).
    private static func luminance(_ colour: UInt32) -> Double {
        func channel(_ value: UInt32) -> Double {
            let c = Double(value & 0xFF) / 255
            return c <= 0.03928 ? c / 12.92 : pow((c + 0.055) / 1.055, 2.4)
        }
        return 0.2126 * channel(colour >> 16) + 0.7152 * channel(colour >> 8) + 0.0722 * channel(colour)
    }
}

extension XCUIAccessibilityAuditType {
    /// Which kind of audit, in a word.
    var called: String {
        switch self {
        case .contrast: "contrast"
        case .elementDetection: "elementDetection"
        case .hitRegion: "hitRegion"
        case .sufficientElementDescription: "sufficientElementDescription"
        case .dynamicType: "dynamicType"
        case .textClipped: "textClipped"
        case .trait: "trait"
        default: "type \(rawValue)"
        }
    }
}

extension XCUIElement.ElementType {
    /// The kind of element, in a word.
    var called: String {
        switch self {
        case .button: "button"
        case .staticText: "text"
        case .image: "image"
        case .cell: "cell"
        case .textField: "textField"
        case .secureTextField: "secureTextField"
        case .searchField: "searchField"
        case .textView: "textView"
        case .switch: "switch"
        case .toggle: "toggle"
        case .link: "link"
        case .navigationBar: "navigationBar"
        case .other: "other"
        case .segmentedControl: "segmentedControl"
        case .slider: "slider"
        case .menuItem: "menuItem"
        case .menuButton: "menuButton"
        case .scrollView: "scrollView"
        case .collectionView: "collectionView"
        case .table: "table"
        case .window: "window"
        case .tabBar: "tabBar"
        case .toolbar: "toolbar"
        case .alert: "alert"
        case .sheet: "sheet"
        case .picker: "picker"
        case .pickerWheel: "pickerWheel"
        case .progressIndicator: "progressIndicator"
        case .activityIndicator: "activityIndicator"
        case .map: "map"
        case .webView: "webView"
        case .icon: "icon"
        case .group: "group"
        default: "type \(rawValue)"
        }
    }
}
