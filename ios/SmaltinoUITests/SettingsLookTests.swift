import XCTest

/// The settings and the forms that choose, drawn as the other lists are (ListRow,
/// SectionHeader), as Android's SettingsLookTest has them: the account's page, its security,
/// its settings and its devices; a room's settings, exporting it, a poll, an emoji of one's
/// own, a new room, and what parental control allows. Each is kept as a picture
/// (`settings-…`) and measured (ListLook.swift): a setting is one switch, the whole of its
/// row, which a touch on its words turns, its words where the card's begin and what it means
/// under them; what does something is a row of one line (56 points) with its drawing, red
/// where it cannot be undone; what is known is a row with its value under it; a choice is a
/// row with its mark where the drawings are; and every header is in the primary colour, its
/// words in line with the rows' (or their drawings').
final class SettingsLookTests: RoomTest {
    /// Every screen pictured is looked over for accessibility as well (Audit.swift).
    override var audited: Bool { true }

    func testTheAccountsPages() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "pia\(run)"
        // The account's first device, which vouches for itself, with a recovery key.
        try await lab.register(me, "pia-secret-1")
        let first = try await Peer.signIn(lab, me, "pia-secret-1")
        try await eventually("the first device to vouch for itself", seconds: 60) { first.security?.device == .verified }
        let key = try await first.client.newRecoveryKey()
        try await eventually("recovery to be set up", seconds: 60) { first.security?.recovery == .enabled }

        // Signed in on the app as a second device: told it is not verified, and taken there.
        signIn(lab, me, "pia-secret-1", device: .later)
        let verify = element("notice Verify")
        XCTAssertTrue(verify.waitForExistence(timeout: 60), "word that this device is not verified")
        tap(verify, until: showing("This device is not verified yet."), "the security screen")
        let reset = element("reset-identity")
        reach(reset, "the way to start over")
        settle()
        shot("settings-security-unverified")
        // (Where the page's words begin: its rows' drawings stand there.)
        let page = showing("This device is not verified yet.").frame.minX
        actionRow("verify-with-device", drawingAt: page)
        actionRow("reset-identity", drawingAt: page)
        danger("reset-identity", "starting over")
        plain(element("verify-with-device"), "verifying with another device")

        // Starting over asks once more, in an alert (as Android's and the web's dialog): the
        // way out first, the answer last in red words. Left there.
        tap(reset, until: showing("people who verified you are told"), "the question whether to start over")
        settle()
        shot("settings-start-over")
        // (An alert's button is found twice, the one in the other: the first of them.)
        let asked = app.alerts.firstMatch
        let starting = asked.buttons["reset-start"].firstMatch
        let cancel = asked.buttons["Cancel"].firstMatch
        check(asked.exists && starting.exists, "starting over asked in an alert")
        if starting.exists {
            answers(cancel, then: starting, "starting over's answers")
            redWords(starting, "starting over, in the alert")
            cancel.tap()
        } else if app.buttons["Cancel"].exists {
            app.buttons["Cancel"].tap()
        }
        XCTAssertTrue(showing("people who verified you are told").waitForNonExistence(timeout: 10), "the question, gone")

        // Verified with the recovery key: a new one is offered.
        let entry = element("recovery-key-entry")
        reach(entry, "the field for the key")
        entry.tap()
        entry.typeText(key)
        reach(element("verify-with-key"), "the way to verify with the key")
        element("verify-with-key").tap()
        XCTAssertTrue(element("device-verified").waitForExistence(timeout: 60), "this device verified")
        let newKey = labelled("new-recovery-key", "Create a new recovery key")
        reach(newKey, "the way to a new recovery key")
        settle()
        shot("settings-security")
        actionRow(newKey, "a new recovery key", drawingAt: element("device-verified").frame.minX)
        app.buttons["security-close"].tap()
        XCTAssertTrue(app.buttons["security-close"].waitForNonExistence(timeout: 10), "the security screen, gone")

        // The settings' list: who is signed in, then the subjects, each with its drawing, its
        // name and, where it says something, how it stands now under that.
        openSettings()
        settle()
        shot("settings-list")
        let subjects = ["devices", "security", "notifications", "privacy", "parental",
                        "conversations", "appearance", "language", "about"].map { "settings-\($0)" }
        for id in subjects {
            reach(element(id), "the subject \(id)")
            actionRow(id, least: !["settings-devices", "settings-privacy", "settings-conversations"].contains(id))
        }
        inLine(subjects, "the settings' subjects")

        // The account's page: who is signed in, the other accounts, and the account itself.
        openSettings("account")
        settle()
        shot("settings-account")
        // One's name and status, each on a sheet whose answer is at its bar's end.
        sheet(element("change-name"), answer: "own-name-save", "settings-name", "the sheet for one's name")
        sheet(element("own-status"), answer: "save-status", "settings-status", "the sheet for one's status")
        reach(element("add-account"), "the accounts")
        settle()
        shot("settings-account-accounts")
        actionRow("add-account")
        // (Where its drawing's place begins: 40 before its words, 24 for the drawing and 16 to
        // the words. Not from the middle of its drawing's ink, as the other headers are: a
        // person with a plus at the side has that 2 points right of its place's middle, and the
        // header, in line, was found 2.17 off it, 28 November.)
        header("Accounts", "accounts-head", at: measured["add-account"].map { $0.words - 40 })
        let deleting = element("delete-account")
        reach(deleting, "the account itself")
        settle()
        shot("settings-account-itself")
        let itself = ["change-password", "delete-account"]
        for id in itself { actionRow(id) }
        inLine(itself, "the account's rows")
        danger("delete-account", "deleting the account")
        plain(element("change-password"), "changing the password")
        header("Account", "account-head", at: measured["change-password"].map { $0.drawing - 12 })
        sheet(element("change-password"), answer: "password-change", "settings-change-password", "the sheet for another password")
        if element("add-email").exists {
            reach(element("add-email"), "the way to add an email address")
            actionRow("add-email")
            header("Email addresses", "emails-head", at: measured["add-email"].map { $0.drawing - 12 })
            // (Where there is none yet: its words in a row over the way to add one.)
            let none = showing("No email address is on your account yet.")
            if none.exists {
                rowsTouch(from: none, to: element("add-email"), "the card of email addresses")
            }
            sheet(element("add-email"), answer: "email-send", "settings-add-email", "the sheet to add an email address")
        }

        // Deleting it asks once more: what was sent forgotten too, a switch the whole row turns;
        // its answer a red row at the form's end, as iOS's own settings have it, not in the bar.
        tap(deleting, until: element("delete-password"), "the question")
        settle()
        shot("settings-delete-account")
        let field = element("delete-password")
        if there(field, "the password's field") {
            switchRow("delete-erase", "Also ask the server to forget what you sent", words: field.frame.minX, least: 56, turned: true)
        }
        notInTheBar(app.buttons["delete-confirm"], "deleting the account, its answer")
        app.buttons["cancel"].tap()
        XCTAssertTrue(element("delete-password").waitForNonExistence(timeout: 10), "the question, gone")

        // What this is.
        openSettings("about")
        let version = labelled("about-version", "Version")
        reach(version, "what this is")
        settle()
        shot("settings-account-about")
        let facts = ["about-account", "about-device", "about-version"]
        for id in facts { rowHeight(element(id), least: 72, id) }
        let known = facts.compactMap { wordsBegin(element($0)) }
        note("what is known: words from \(known)")
        if let inCard = known.first {
            check(known.count == facts.count && known.allSatisfy { abs($0 - inCard) < 2 }, "what is known, in line: \(known)")
        }
        closeAccount()

        // The settings, a subject at a time.
        openSettings("notifications")
        let push = element("push")
        XCTAssertTrue(push.waitForExistence(timeout: 30), "whether push works")
        settle()
        shot("settings-notifications")
        // (Where a card's words begin: what is known of push, with nothing before it.)
        let inCard = wordsBegin(push) ?? 0
        note("a card's words from \(inCard)")
        rowHeight(push, least: 72, "push")
        header("Conversations of two", "one-to-one-head", at: inCard)
        header("Groups", "groups-head", at: inCard)
        // What is heard of, chosen with chips (Choices.swift): 32 high, from where the card's
        // words begin, 8 apart.
        let heard = [app.buttons["hearing-one-to-one-all"], app.buttons["hearing-one-to-one-mentions"]]
        reach(heard[1], "the chips of what is heard")
        chips(heard, from: inCard, "what is heard of, in conversations of two")
        reach(element("keyword-entry"), "the keywords")
        settle()
        shot("settings-hearing")
        for (id, title) in [("room-mentions", "Messages to everyone (@room)"), ("invitations", "Invitations")] {
            switchRow(id, title, words: inCard)
        }
        header("Keywords", "keywords-head", at: inCard)
        // (Each row measured on the way down the page, before what comes after it is reached: a
        // list draws only the rows on the screen, and `reach` goes down alone.)
        openSettings("privacy")
        settle()
        shot("settings-privacy")
        for (id, title) in [("read-receipts", "Read receipts"), ("online-status", "Online status"),
                            ("previews", "Link previews in encrypted rooms"), ("maps", "Maps in encrypted rooms")] {
            switchRow(id, title, words: inCard, turned: id == "previews")
        }
        openSettings("conversations")
        reach(app.segmentedControls["show-media"], "when pictures show")
        settle()
        shot("settings-conversations")
        header("Pictures and videos", "pictures-head", at: inCard)
        header("Show pictures and videos", "show-media-head", at: inCard)
        for (id, title) in [("invite-pictures", "Pictures in invitations"), ("send-smaller", "Send pictures smaller"),
                            ("show-unread-counts", "Show unread counts"), ("effects", "Effects")] {
            switchRow(id, title, words: inCard)
        }
        // The language; then how the app looks, with the theme and smaltino's accent among it
        // (ThemesTests has what they do). The themes are a card of eight rows: its header is
        // measured on the way down, as by the accents it has gone out of sight above, where a
        // list no longer draws it.
        openSettings("language")
        reach(app.buttons["language-nl"], "the languages")
        shot("settings-language")
        chips([app.buttons["language-device"], app.buttons["language-nl"]], from: inCard, "the languages")
        openSettings("appearance")
        reach(element("theme-head"), "the themes")
        header("Theme", "theme-head", at: inCard)
        reach(element("accent-green"), "smaltino's accents")
        settle()
        shot("settings-theme")
        header("Accent colour", "accent-head", at: inCard)
        reach(app.segmentedControls["text-size"], "how the app looks")
        settle()
        shot("settings-appearance")
        for (title, id) in [("Appearance", "appearance-head"), ("Text size", "text-size-heading")] {
            header(title, id, at: inCard)
        }
        // The page of security: the way to verifying and the recovery key, and the lock.
        openSettings("security")
        settle()
        shot("settings-safety")
        actionRow("security", least: true)
        switchRow("app-lock", "App lock", words: inCard)
        // The lock's code, chosen on a sheet whose answer is at its bar's end. Left there.
        app.switches["app-lock"].coordinate(withNormalizedOffset: CGVector(dx: 0.92, dy: 0.5)).tap()
        let lockNext = app.buttons["lock-next"]
        XCTAssertTrue(lockNext.waitForExistence(timeout: 15), "the sheet for the lock's code")
        settle()
        shot("settings-lock-code")
        inTheBar(lockNext, wayOut: app.buttons["cancel"], "the lock's code, its answer")
        app.buttons["cancel"].tap()
        XCTAssertTrue(lockNext.waitForNonExistence(timeout: 10), "the lock's sheet, gone")
        // Parental control, once it has a code (each step's answer at the bar's end): the
        // switch, what is allowed, the code.
        openSettings("parental")
        setParentalCode(looked: true)
        reach(element("parental-change-code"), "the way to another code")
        settle()
        shot("settings-parental")
        switchRow("parental", "Use parental control", words: inCard)
        let allowed = element("parental-choose")
        rowHeight(allowed, high: 56, "what is allowed")
        check(wordsBegin(allowed).map { abs($0 - inCard) < 2 } == true, "what is allowed: its words in the card's line")
        check(allowed.label.hasPrefix("Allowed"), "what is allowed: \(allowed.label)")
        actionRow("parental-change-code")
        closeAccount()

        // The devices: this one, the first (which the account vouches for), and two more that
        // nothing vouches for, all chosen at once.
        let more = [try await Peer.signIn(lab, me, "pia-secret-1"), try await Peer.signIn(lab, me, "pia-secret-1")]
        openSettings("devices")
        XCTAssertTrue(element("devices current").waitForExistence(timeout: 60), "the devices")
        for other in more + [first] {
            XCTAssertTrue(element("device \(other.client.deviceId())").waitForExistence(timeout: 90), "a device, listed")
        }
        let all = element("select all")
        reach(all, "the way to choose them all")
        all.tap()
        XCTAssertTrue(showing("2 devices selected").waitForExistence(timeout: 10), "both chosen")
        settle()
        shot("settings-devices")
        // Signing them out, in the bar under the list: red words, never a red ground.
        redWords(app.buttons["sign out chosen"], "signing the chosen devices out")
        let linking = element("link-device")
        rowHeight(linking, least: 72, "linking a device")
        let deviceWords = wordsBegin(linking) ?? inCard
        check(abs(deviceWords - inCard) < 2, "linking a device: its words from \(deviceWords)")
        for (id, title) in [("devices current", "This device"), ("devices verified", "Verified (1)"),
                            ("devices unverified", "Not verified (2)")] {
            header(title, id, at: inCard)
        }
        check(element("devices verified").label == "Verified (1)", "the verified, counted: \(element("devices verified").label)")
        actionRow(all, "choosing all")
        let firstRow = element("device \(first.client.deviceId())")
        rowHeight(firstRow, least: 84, "the first device")
        markedRow(firstRow, "the first device", box: measured["choosing all"], words: measured["choosing all"]?.words)
        check(firstRow.label.contains("Verified"), "the first device, its trust said: \(firstRow.label)")
        // This one, without a box: its words where the card's begin.
        let mine = app.descendants(matching: .any).matching(NSPredicate(format: "identifier BEGINSWITH 'device ' AND label CONTAINS 'Smaltino on'")).firstMatch
        rowHeight(mine, least: 72, "this device")
        check(wordsBegin(mine).map { abs($0 - inCard) < 2 } == true, "this device: its words from \(wordsBegin(mine) ?? -1)")
        // The last sign-in need not be last in the list. At the usual text size
        // both rows fit together, including the trust labels below the names.
        let count = element("devices-selected")
        let signOut = app.buttons["sign out chosen"]
        let selected = more.map { other in
            let id = other.client.deviceId()
            return (row: element("device \(id)"), verify: app.buttons["verify \(id)"])
        }
        for (row, button) in selected {
            bringVerifyIntoView(button, above: count, including: row)
        }
        settle()
        let window = app.windows.firstMatch.frame
        let bar = count.frame
        let action = signOut.frame
        let frames = selected.map { pair in
            let row = pair.row.frame
            let button = pair.verify.frame
            let bounds = row.union(button)
            check(clearOfBar(bounds, in: window, above: bar) && bounds.maxY < action.minY - 16,
                  "the whole device row and Verify above the selection bar \(bounds), \(bar), \(action)")
            check(pair.verify.exists && pair.verify.isEnabled && pair.verify.isHittable, "the way to verify this device")
            return (row: row, button: button)
        }
        check(frames[0].row.maxY <= frames[1].row.minY || frames[1].row.maxY <= frames[0].row.minY,
              "two distinct devices chosen")
        shot("settings-devices-chosen")
        check(count.frame == bar && signOut.frame == action, "the selection bar stayed in place for the picture")
        for (index, pair) in selected.enumerated() {
            let (row, button) = pair
            check(row.frame == frames[index].row && button.frame == frames[index].button && button.isHittable,
                  "the device and Verify stayed in place for the picture")
            note("chosen device \(index + 1) \(row.frame), Verify \(button.frame), selection bar \(bar), sign out \(action)")
            rowHeight(row, least: 84, "a device not verified")
            markedRow(row, "a device not verified", box: measured["choosing all"], words: measured["choosing all"]?.words)
            check(row.isSelected, "a device not verified, chosen")
            looks(ownGround(button) != nil, "verifying a device: outlined, a ground of its own")
        }

        // Signing them out asks for the password, on a sheet whose answer, which cannot be
        // undone, is a red row at its end, not in its bar.
        tap(signOut, until: app.secureTextFields["sign-out password"], "the password asked for")
        settle()
        shot("settings-sign-out-devices")
        notInTheBar(app.buttons["sign out confirm"], "signing the chosen devices out, its answer")
        app.buttons["cancel"].tap()
        XCTAssertTrue(app.secureTextFields["sign-out password"].waitForNonExistence(timeout: 10), "the question, gone")
    }

    /// At the largest size of text (AX5), a button that would squeeze the words beside it
    /// stands under them instead (LargeText.swift, docs/STYLE.md): the way to sign the chosen
    /// devices out under how many are chosen, a device's Verify under its words; the tick of
    /// "Select all" stands clear of its words; and the segmented choices of how the app looks
    /// are a chip each, on as many lines as they need.
    /// The box a message is written in, which keeps its row, is noted. Kept as pictures
    /// (`largest-…`).
    func testAtTheLargestTextAButtonStandsUnderWordsItWouldSqueeze() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "pib\(run)"
        let mine = try await lab.register(me, "pib-secret-1")
        // The account's first device, which vouches for itself, with a recovery key; and two
        // more that nothing vouches for.
        let first = try await Peer.signIn(lab, me, "pib-secret-1")
        try await eventually("the first device to vouch for itself", seconds: 60) { first.security?.device == .verified }
        let key = try await first.client.newRecoveryKey()
        try await eventually("recovery to be set up", seconds: 60) { first.security?.recovery == .enabled }
        let more = [try await Peer.signIn(lab, me, "pib-secret-1"), try await Peer.signIn(lab, me, "pib-secret-1")]
        // A conversation to write in.
        let bo = try await lab.register("bo\(run)", "bo-secret-1", signedIn: true)
        let room = "Glaze \(run)"
        let roomId = try await bo.createRoom(named: room, invite: [mine.userId])
        try await bo.send("the kiln is warm", to: roomId)

        app.launchArguments += ["-UIPreferredContentSizeCategoryName", "UICTContentSizeCategoryAccessibilityXXXL"]
        signIn(lab, me, "pib-secret-1", device: .later)
        // This device verified with the key, so that it may verify the others.
        let verify = element("notice Verify")
        XCTAssertTrue(verify.waitForExistence(timeout: 60), "word that this device is not verified")
        tap(verify, until: element("recovery-key-entry"), "the security screen")
        let entry = element("recovery-key-entry")
        reach(entry, "the field for the key")
        entry.tap()
        entry.typeText(key)
        // At this size iOS reports the button hittable with just two points of it
        // inside the window, behind the keyboard. Draw the whole button above the
        // keyboard, including its glass edge (as in Audit.swift), before tapping.
        let withKey = element("verify-with-key")
        let window = app.windows.firstMatch
        let keyboard = app.keyboards.firstMatch
        let inSight = {
            guard withKey.exists else { return false }
            let frame = withKey.frame
            return window.frame.contains(frame) && (!keyboard.exists || frame.maxY <= keyboard.frame.minY - 24)
                && withKey.isHittable
        }
        for _ in 0..<16 {
            if inSight() { break }
            window.coordinate(withNormalizedOffset: CGVector(dx: 0, dy: 0.34)).withOffset(CGVector(dx: 8, dy: 0))
                .press(forDuration: 0.05,
                       thenDragTo: window.coordinate(withNormalizedOffset: CGVector(dx: 0, dy: 0.14)).withOffset(CGVector(dx: 8, dy: 0)),
                       withVelocity: .slow, thenHoldForDuration: 0.3)
        }
        XCTAssertTrue(inSight() && withKey.isEnabled, "the way to verify with the key above the keyboard")
        withKey.tap()
        XCTAssertTrue(element("device-verified").waitForExistence(timeout: 60), "this device verified")
        app.buttons["security-close"].tap()
        XCTAssertTrue(app.buttons["security-close"].waitForNonExistence(timeout: 10), "the security screen, gone")

        // The box: what it asks for ("Message…") still fits beside the plus and the emoji, which
        // keep their 48 points (measured 2026-12-10: the field 234 of the box's 330), so iOS
        // keeps its row there; the web, whose buttons grow with the text, gives the words a
        // line of their own. Noted and pictured.
        accept(room, saying: "the kiln is warm")
        let field = element("composer")
        XCTAssertTrue(field.waitForExistence(timeout: 30), "the box")
        settle()
        shot("largest-box")
        note("largest: the box \(element("composer-box").frame), its field \(field.frame), the plus \(element("attach").frame), the emoji \(element("emoji-button").frame)")
        back()

        // The settings: who is signed in, and the subjects under that.
        openSettings()
        settle()
        shot("largest-account")

        // How the app looks: its segmented choices a chip each (Choices.swift,
        // `chipsAtLargeText`), the chosen one selected, on as many lines as they need, each
        // within the page. (At this size the pages are long: each place on them is drawn into
        // sight by `bringInto`, which goes further than `reach`.)
        let looks = element("settings-appearance")
        bringInto(looks, "the way to how the app looks")
        tap(looks, until: element("settings-page-appearance"), "how the app looks")
        let page = app.windows.firstMatch.frame
        for (id, count) in [("appearance", 4), ("text-size", 3)] {
            let chips = (0..<count).map { element("\(id)-\($0)") }
            bringInto(chips[count - 1], "how the app looks: \(id)")
            settle()
            shot("largest-settings-\(id)")
            let frames = chips.map(\.frame)
            note("largest: \(id) \(frames)")
            check(chips.allSatisfy(\.exists) && !app.segmentedControls[id].exists, "\(id): a chip each, not segments")
            check(chips[0].isSelected && !chips.dropFirst().contains { $0.isSelected }, "\(id): the first chosen, alone")
            check(frames.allSatisfy { $0.minX >= page.minX && $0.maxX <= page.maxX }, "\(id): each chip within the page: \(frames)")
            check(Set(frames.map { Int($0.minY.rounded()) }).count > 1, "\(id): the chips on more than one line: \(frames)")
        }
        closeAccount()

        // The devices, two of them chosen: the way to sign them out under how many are chosen.
        openSettings()
        let devices = element("settings-devices")
        bringInto(devices, "the way to the devices")
        tap(devices, until: element("devices current"), "the devices")
        let all = element("select all")
        bringInto(all, "the way to choose them all", seconds: 90)
        all.tap()
        let count = element("devices-selected")
        XCTAssertTrue(count.waitForExistence(timeout: 10), "both chosen")
        settle()
        shot("largest-devices-chosen")
        // The tick of "Select all" clear of its words: the drawing grows with the text, and its
        // frame with it (ListRow.swift, `drawingSide`), so that the 16 points between them stay.
        // In a frame of 24 it reached over them and touched the "S". Measured as the dark ink
        // across the row's middle, the tick and then the words, apart; above the bar of how
        // many are chosen, which covers the foot of the screen at this size (and whose words
        // were measured instead where the row lay under it): the list drawn up until the row
        // stands clear of it, in the margin beside the cards, as `bringInto` drags.
        let clear = { self.clearOfBar(all.frame, in: window.frame, above: count.frame) }
        for _ in 0..<6 where !clear() {
            window.coordinate(withNormalizedOffset: CGVector(dx: 0, dy: 0.5)).withOffset(CGVector(dx: 8, dy: 0))
                .press(forDuration: 0.05,
                       thenDragTo: window.coordinate(withNormalizedOffset: CGVector(dx: 0, dy: 0.35)).withOffset(CGVector(dx: 8, dy: 0)),
                       withVelocity: .default, thenHoldForDuration: 0.3)
        }
        settle()
        let ticked = all.frame
        check(clear(), "\"Select all\" clear of the bar of how many are chosen: \(ticked), \(count.frame)")
        let ink = inkRuns(in: CGRect(x: ticked.minX, y: ticked.midY - 8, width: ticked.width, height: 16), gap: 4)
        shot("largest-devices-select-all")
        note("largest: select all \(ticked), its ink \(ink)")
        check(ink.count >= 2 && ink[0].lowerBound < ticked.minX + 48 && ink[1].lowerBound - ink[0].upperBound >= 8,
              "the tick of \"Select all\" at the row's start, clear of its words, 8 points or more: \(ink)")
        let signOut = app.buttons["sign out chosen"]
        note("largest: how many chosen \(count.frame), the way to sign them out \(signOut.frame)")
        check(signOut.frame.minY >= count.frame.maxY - 1, "the way to sign them out under how many: \(signOut.frame), \(count.frame)")
        check(abs(signOut.frame.minX - count.frame.minX) < 2, "the way to sign them out where how many begins: \(signOut.frame), \(count.frame)")
        // Each one's Verify under its words, at the row's foot, where they begin (after the
        // box to tick), the words keeping the width of the row. (The row is known as a whole:
        // beside its words, the Verify stood at its end, in its middle.) The other row's
        // button can be in plain sight while this one is behind the bar and still reports
        // itself hittable. Check this device's button on both sides of the screenshot.
        for (at, other) in more.enumerated() {
            let verify = app.buttons["verify \(other.client.deviceId())"]
            bringVerifyIntoView(verify, above: count)
            settle()
            let row = element("device \(other.client.deviceId())").frame
            let button = verify.frame
            let bar = count.frame
            let name = "largest-devices-verify-\(at + 1)"
            check(verify.isEnabled && verify.isHittable && clearOfBar(button, in: window.frame, above: bar),
                  "\(name): the whole Verify button \(button) above the selection bar \(bar)")
            shot(name)
            check(verify.frame == button && count.frame == bar && verify.isHittable, "\(name): Verify stayed in place for the picture")
            note("largest: a device \(row), its Verify \(button)")
            note("\(name): Verify ends at \(button.maxY), the selection count begins at \(bar.minY)")
            check(button.minY > row.midY && button.maxY <= row.maxY + 1, "a device's Verify under its words, at the row's foot: \(button), \(row)")
            check(button.minX > row.minX + 24 && button.minX < row.midX, "a device's Verify where its words begin: \(button), \(row)")
        }
    }

    /// At the largest size of text (AX5), what stands beside words it would break goes under
    /// them, where they begin, as on Android and the web (docs/STYLE.md, "Large text"): a
    /// room's time and badge at its row's end, under its name and what was said last (beside
    /// them at the usual size); a ring's two answers, together (where the lab server has an
    /// SFU to call through). The attach panel puts as
    /// many of its round buttons to a line as fit whole, each at most half of it, and the card
    /// of what is answered keeps three lines of the message, its × over its words where the
    /// longest word of the name would break beside it, and is no higher than leaves the box
    /// room to write in over the keyboard, its words scrolling within it. Pictured at AX5 and
    /// at the usual size (`ends-large-…`, `ends-usual-…`), where nothing of this changes.
    func testAtTheLargestTextWhatStandsBesideWordsGoesUnderThem() async throws {
        // (Every size pictured, even where something before it was not as it should be.)
        continueAfterFailure = true
        let lab = try Lab()
        let run = Lab.run
        let me = "pew\(run)"
        let mine = try await lab.register(me, "pew-secret-1", signedIn: true)
        let bo = try await lab.register("bo\(run)", "bo-secret-1", signedIn: true)
        _ = try await lab.call("PUT", "/_matrix/client/v3/profile/\(bo.userId)/displayname", ["displayname": "Bartholomew Vermeer"], token: bo.token)
        // Kiln club, where Ada (a heading of one line) says something long; Glazing
        // masterclass, where Bo (one of several lines at AX5) says "ok".
        let ada = try await lab.register("ada\(run)", "ada-secret-1", signedIn: true)
        _ = try await lab.call("PUT", "/_matrix/client/v3/profile/\(ada.userId)/displayname", ["displayname": "Ada"], token: ada.token)
        let kiln = "Kiln club \(run)"
        let kilnId = try await bo.createRoom(named: kiln, invite: [mine.userId, ada.userId])
        try await mine.join(kilnId)
        try await ada.join(kilnId)
        try await bo.send("the kiln is warm", to: kilnId)
        let long = "The kiln reached cone six overnight and the glazes came out glossy"
        try await ada.send(long, to: kilnId)
        let glazing = "Glazing masterclass \(run)"
        let glazingId = try await bo.createRoom(named: glazing, invite: [mine.userId])
        try await mine.join(glazingId)
        try await bo.send("the shelf is full", to: glazingId)
        try await bo.send("ok", to: glazingId)
        // Bo rings from a device of his own, where there is an SFU to call through.
        let sfu = !(ProcessInfo.processInfo.environment["SMALTINO_SFU"] ?? "").isEmpty
        var bob: Peer?
        if sfu { bob = try await Peer.signIn(lab, "bo\(run)", "bo-secret-1") }

        let largest = ["-UIPreferredContentSizeCategoryName", "UICTContentSizeCategoryAccessibilityXXXL"]
        app.launchArguments += ["--no-microphone"] + largest
        signIn(lab, me, "pew-secret-1")
        try await ends("large", room: glazing, roomId: glazingId, kiln: kiln, long: long, bob: bob)
        // The same at the usual size, pictured, the room unread again.
        try await bo.send("and the kiln is cool", to: glazingId)
        app.terminate()
        app.launchArguments = app.launchArguments.filter { !largest.contains($0) && $0 != "--forget-everything" }
        app.launch()
        XCTAssertTrue(app.navigationBars.firstMatch.waitForExistence(timeout: 60), "the app, at the usual size")
        if app.buttons["room-title"].waitForExistence(timeout: 5) {
            back()
            _ = app.buttons["room-title"].waitForNonExistence(timeout: 10)
        }
        try await ends("usual", room: glazing, roomId: glazingId, kiln: kiln, long: long, bob: bob)
    }

    /// A ring, the card of what is answered and the attach panel at one size
    /// (`size`: "large" is AX5, where they are measured; "usual" is pictured only).
    private func ends(_ size: String, room: String, roomId: String, kiln: String, long: String, bob: Peer?) async throws {
        let large = size == "large"
        // The room's row, unread, in sight. (At AX5 it stands at the list's foot, under the
        // banner of recovery: the list drawn up until it is whole in sight, or at the top. In
        // the margin, as `bringInto` drags.)
        let row = app.buttons["room \(room)"]
        XCTAssertTrue(row.waitForExistence(timeout: 60), "\(size): the room in the list")
        try await eventually("\(size): its badge", seconds: 30) { row.label.contains("unread") }
        let window = app.windows.firstMatch
        for _ in 0..<8 where row.frame.maxY > window.frame.maxY - 8 && row.frame.minY > window.frame.minY + 120 {
            window.coordinate(withNormalizedOffset: CGVector(dx: 0, dy: 0.75)).withOffset(CGVector(dx: 8, dy: 0))
                .press(forDuration: 0.05, thenDragTo: window.coordinate(withNormalizedOffset: CGVector(dx: 0, dy: 0.45)).withOffset(CGVector(dx: 8, dy: 0)),
                       withVelocity: .default, thenHoldForDuration: 0.3)
        }
        settle()
        shot("ends-\(size)-rooms")
        rowEnd(row, large: large, size)

        // Bo rings: the two answers under who is calling, together, where the words begin.
        if let bob {
            let atBob = CallSeen()
            let bobs = CallSession(client: bob.client, roomId: roomId, roomName: room, encrypted: false, standIn: true) { atBob.state = $0 }
            bobs.start()
            let told = element("ring-told")
            try await eventually("\(size): the ring", seconds: 60) { told.exists && told.label.contains(room) }
            settle()
            shot("ends-\(size)-ring")
            let said = told.frame
            let answer = element("ring-answer").frame
            let decline = element("ring-decline").frame
            note("\(size): the ring's words \(said), its answer \(answer), its decline \(decline)")
            if large {
                check(answer.minY >= said.maxY - 1, "the answer under who is calling: \(answer), \(said)")
                check(abs(answer.minX - said.minX) < 2, "the answer where the words begin: \(answer), \(said)")
                check(abs(decline.midY - answer.midY) < 1 && decline.minX > answer.maxX, "the two answers side by side: \(answer), \(decline)")
            }
            element("ring-decline").tap()
            try await eventually("\(size): the ring gone") { !self.element("ring").exists }
            try await atBob.eventually("\(size): bo out of the call", seconds: 60, in: self) { atBob.state?.over == true }
            bobs.leave()
        }

        // The card of what is answered: Bo's name in it on more lines than one at AX5, rather
        // than cut short, over his "ok" (a line); three lines of Ada's long message under her
        // name (a line), in Kiln club. Its heading and its words are in the same size, the
        // subheadline's, 2 apart. The × beside them; at AX5 over them where beside them the
        // longest word of the name would break ("Bartholome", "w"), the words then reaching
        // under it, each line of Bo's name a word, whole. And at AX5 the card no higher than
        // leaves the box at least 44 points of its words in sight over the keyboard (a name of
        // two lines over its message left 27 of them, and the × under the words 5), its words
        // scrolling within it. (Answering brings the keyboard up, which at AX5 leaves no
        // message in sight: one answer in each room, after the panel behind the plus there.)
        let line = UIFont.preferredFont(forTextStyle: .subheadline, compatibleWith: UITraitCollection(
            preferredContentSizeCategory: large ? .accessibilityExtraExtraExtraLarge : .large)).lineHeight
        let drafting = element("drafting")
        let field = element("composer")
        func answering(_ text: String, over: Bool = false) -> Int {
            pressInSight(message(text), until: element("action-reply"), "\(size): what can be done with \(text)")
            element("action-reply").tap()
            XCTAssertTrue(drafting.waitForExistence(timeout: 10), "\(size): the card of what is answered")
            settle()
            let said = drafting.frame
            let cancel = element("draft-cancel").frame
            note("\(size): the card over \(text): \(said), its × \(cancel), a line \(line)")
            if over {
                // (Its foot, where nothing is drawn, over the room above their first letters.)
                check(cancel.midY < said.minY && said.maxX > cancel.minX + 1,
                      "the × over the words, which reach under it: \(cancel), \(said)")
            } else {
                check(cancel.minX >= said.maxX - 1 && cancel.minY < said.midY, "the × beside the words: \(cancel), \(said)")
            }
            // The box's words, in sight over the keyboard.
            let keyboard = app.keyboards.firstMatch
            let box = field.frame
            let seen = keyboard.exists ? min(box.maxY, keyboard.frame.minY) - box.minY : box.height
            note("\(size): the box's words \(box), the keyboard \(keyboard.exists ? "\(keyboard.frame)" : "down"): \(seen) of them in sight")
            if large {
                check(keyboard.exists, "the keyboard up for the answer")
                check(seen >= 44, "the box's words at least 44 high over the keyboard: \(seen), \(box)")
            }
            return Int(((said.height - 2) / line).rounded())
        }
        tap(row, until: message("ok"), "\(size): the conversation in \(room)")
        let named = answering("ok", over: large) - 1
        shot("ends-\(size)-answering-named")
        note("\(size): Bo's name in the card, \(named) lines")
        if large {
            check(named > 1, "Bo's name on more lines than one: \(named)")
            // Each line of it a word, whole: one run of ink (a line that ended inside
            // "Bartholomew" left its "w" before "Vermeer" on the next). Judged where the whole
            // of the line is in sight in the card, over the box, where the card ends, and under
            // the ×'s drawing: its first as it comes, the next once the words are drawn up
            // within the card, which is a drag away, the × staying where it was.
            let cancel = element("draft-cancel").frame
            func lines() -> [(rows: ClosedRange<CGFloat>, runs: [ClosedRange<CGFloat>])] {
                let said = drafting.frame
                let top = max(said.minY + 4, cancel.midY + 8)
                return inkLines(in: CGRect(x: said.minX - 2, y: top, width: said.width + 4,
                                           height: max(0, min(said.maxY, field.frame.minY - 1) - top)), gap: 9)
            }
            let first = lines()
            let said = drafting.frame
            let foot = min(said.maxY, field.frame.minY - 12)
            app.coordinate(withNormalizedOffset: .zero).withOffset(CGVector(dx: said.minX + 40, dy: foot - 4))
                .press(forDuration: 0.05, thenDragTo: app.coordinate(withNormalizedOffset: .zero).withOffset(CGVector(dx: said.minX + 40, dy: foot - 64)),
                       withVelocity: .slow, thenHoldForDuration: 0.3)
            settle()
            shot("ends-large-answering-named-scrolled")
            let then = lines()
            let moved = drafting.frame
            let still = element("draft-cancel").frame
            note("large: the card's words drawn up, \(said) to \(moved), its × \(still)")
            check(moved.minY < said.minY - 8, "the card's words drawn up within it: \(said), \(moved)")
            check(abs(still.minX - cancel.minX) < 1 && abs(still.minY - cancel.minY) < 1, "the × where it was: \(cancel), \(still)")
            // (A line cut off at the card's edge is lower than a whole one. Where each stands
            // among the words, drawn up or not: one seen whole both times is one line.)
            let tallest = first.map { $0.rows.upperBound - $0.rows.lowerBound }.max() ?? 0
            let shift = said.minY - moved.minY
            let whole = first.map { ($0.rows.lowerBound, $0.runs) } + then.map { ($0.rows.lowerBound + shift, $0.runs) }
            let judged = zip(first + then, whole).filter { $0.0.rows.upperBound - $0.0.rows.lowerBound >= tallest * 0.75 }.map { $0.1 }
            var places: [CGFloat] = []
            for place in judged.map({ $0.0 }).sorted() where places.last.map({ place - $0 > 10 }) ?? true { places.append(place) }
            note("large: the lines of the card in sight, \(first), drawn up \(then)")
            check(places.count >= 2 && judged.allSatisfy { $0.1.count == 1 },
                  "each whole line of the card a word, Bo's name whole: \(places.count) lines, \(judged)")
        }
        element("draft-cancel").tap()
        XCTAssertTrue(drafting.waitForNonExistence(timeout: 10), "\(size): the answer given up")
        back()

        // The attach panel, in Kiln club: at AX5 as many to a line as fit whole, each at most
        // half of it.
        let other = app.buttons["room \(kiln)"]
        bringInto(other, "\(size): \(kiln) in the list")
        tap(other, until: message(long), "\(size): the conversation in \(kiln)")
        tap(element("attach"), until: element("attach-formatting"), "\(size): the panel behind the plus")
        settle()
        shot("ends-\(size)-attach")
        let ids = ["attach-pictures", "attach-photo", "attach-video", "attach-file", "attach-poll", "attach-location", "attach-formatting"]
        let frames = ids.map { element($0).frame }
        let screen = window.frame
        // (Those that stand beside the first: a grid's cells stand in the middle of their row.)
        let first = frames.filter { $0.minY < frames[0].maxY - 1 }.count
        note("\(size): the attach panel's buttons \(frames), \(first) on the first line")
        let panel = element("attach-panel")
        if large {
            check(first < 4, "fewer than four to a line: \(first)")
            check(frames.allSatisfy { $0.minX >= screen.minX - 1 && $0.maxX <= screen.maxX + 1 && $0.width <= screen.width / 2 }, "each within the window, at most half of it: \(frames)")
            // The last of them, drawn up into sight: a word wider than half the line
            // ("Formatting") is made smaller on one line, rather than broken.
            let formatting = element("attach-formatting")
            for _ in 0..<3 {
                guard panel.exists, formatting.waitForExistence(timeout: 5) else { break }
                if formatting.isHittable && formatting.frame.maxY <= screen.maxY - 8 { break }
                if panel.frame.minY > screen.height / 4 {
                    // Draw the sheet up by its handle. A button moving with it can otherwise
                    // take the drag for a tap (AttachPanelTests, reachTheLast).
                    let top = panel.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0)).withOffset(CGVector(dx: 0, dy: 8))
                    top.press(forDuration: 0.1, thenDragTo: window.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.05)),
                              withVelocity: .slow, thenHoldForDuration: 0.2)
                } else {
                    // Drawn up, the buttons below the photos can scroll on their own.
                    let foot = window.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 1)).withOffset(CGVector(dx: 0, dy: -60))
                    foot.press(forDuration: 0.05, thenDragTo: foot.withOffset(CGVector(dx: 0, dy: -200)),
                               withVelocity: .slow, thenHoldForDuration: 0.3)
                }
                settle()
                if panel.exists { still(panel) }
            }
            shot("ends-\(size)-attach-foot")
            if panel.exists, formatting.waitForExistence(timeout: 5) {
                let last = formatting.frame
                note("\(size): Formatting \(last), Gallery \(frames[0])")
                check(formatting.isHittable && last.minY >= screen.minY - 1 && last.maxY <= screen.maxY + 1, "Formatting in sight: \(last), \(screen)")
                check(last.height < frames[0].height + 20, "Formatting on one line, as Gallery: \(last), \(frames[0])")
            } else {
                XCTFail("\(size): Formatting gone after drawing up the attach panel")
            }
        } else {
            check(first == 4, "four to a line at the usual size: \(first)")
        }
        // (Put away as a hand does, from its top edge: drawn up, it is let down first.)
        for _ in 0..<3 where panel.exists {
            panel.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0)).withOffset(CGVector(dx: 0, dy: 8))
                .press(forDuration: 0.1, thenDragTo: app.windows.firstMatch.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.98)),
                       withVelocity: .fast, thenHoldForDuration: 0)
            _ = panel.waitForNonExistence(timeout: 5)
        }

        let lines = answering(long) - 1
        shot("ends-\(size)-answering")
        note("\(size): Ada's message in the card, \(lines) lines")
        if large { check(lines == 3, "the message's lines in the card: \(lines)") }
        if large { showBodyLines(drafting, above: field) }
        element("draft-cancel").tap()
        XCTAssertTrue(drafting.waitForNonExistence(timeout: 10), "\(size): the answer given up again")
        back()
    }

    /// What is known at the end of a room's row, its time and its badge (the theme's colour,
    /// the room unread): at AX5 (`large`) under its words, where they begin (after its
    /// picture, 16 from the row's edge, 40 wide, and 16 more), the time over the badge, and
    /// nothing beside the badge; at the usual size at the row's end, 16 from its edge, beside
    /// the words. Found by the badge's colour and by ink: to XCTest the row is one button.
    private func rowEnd(_ row: XCUIElement, large: Bool, _ size: String) {
        let frame = row.frame
        let words = frame.minX + 16 + 40 + 16
        // The avatar's initial can share the badge colour. Start in the gap after the avatar.
        let content = CGRect(x: words - 8, y: frame.minY, width: frame.maxX - words + 8, height: frame.height)
        guard let badge = box(of: primary, in: content) else {
            check(false, "\(size): the room's badge, in its row \(frame)")
            return
        }
        note("\(size): the room's row \(frame), its badge \(badge)")
        if large {
            // (A band through the badge, short of its round ends: its own ink is one run.)
            let beside = inkRuns(in: CGRect(x: words - 8, y: badge.minY + 3, width: frame.maxX - words + 8, height: max(1, badge.height - 6)))
            // (A band through the time's figures, over the badge: 4 between them, and the
            // foot of the figures some 10 over the foot of their line.)
            let time = inkRuns(in: CGRect(x: frame.minX + 60, y: badge.minY - 32, width: frame.width - 60, height: 12))
            note("\(size): ink beside the badge \(beside), the time's \(time)")
            check(badge.minY > frame.midY, "the badge under the room's words: \(badge), \(frame)")
            check(beside.count == 1, "nothing beside the badge, on a line of its own: \(beside)")
            check(badge.maxX < frame.midX + 60, "the badge towards the words' start, not at the row's end: \(badge), \(frame)")
            check(time.count >= 1 && (time.first?.lowerBound ?? 0) > words - 2 && (time.first?.lowerBound ?? 0) < words + 14,
                  "the time over the badge, where the words begin (\(words)): \(time)")
            check(abs((time.last?.upperBound ?? 0) - badge.maxX) < 4, "the time and the badge ending in line: \(time), \(badge)")
        } else {
            check(abs(badge.maxX - (frame.maxX - 16)) < 2, "the badge at the row's end, 16 from its edge: \(badge), \(frame)")
            check(badge.minY > frame.minY && badge.maxY < frame.maxY, "the badge beside the words, within the row: \(badge), \(frame)")
        }
    }

    /// At AX5 only the top of the first line of the long reply is in sight at first.
    /// Draw each line into view in turn. DraftCard puts a heading and three lines of
    /// the same height in drafting, with 2 points between heading and body. Its scroll
    /// view starts level with the cross and ends 8 points above the field.
    private func showBodyLines(_ drafting: XCUIElement, above field: XCUIElement) {
        let close = element("draft-cancel")
        let cancel = close.frame
        let start = drafting.frame
        let pitch = (start.height - 2) / 4
        let visible = CGRect(x: start.minX - 2, y: cancel.minY, width: start.width + 3,
                             height: field.frame.minY - 8 - cancel.minY)
        guard pitch > 0, visible.height > pitch + 8, visible.width > 44 else {
            XCTFail("No room to scroll the reply: \(start), \(visible)")
            return
        }
        let from = app.coordinate(withNormalizedOffset: .zero)
            .withOffset(CGVector(dx: start.minX + 40, dy: visible.maxY - 4))
        var previous = start
        for i in 1...3 {
            // Aim for the middle, allowing for the first 10 points of the drag before
            // the scroll view moves. Hold before lifting to come to rest at the foot.
            let centre = 2 + (CGFloat(i) + 0.5) * pitch
            let drag = min(visible.height - 8, previous.minY + centre - visible.midY + 10)
            from.press(forDuration: 0.05, thenDragTo: from.withOffset(CGVector(dx: 0, dy: -drag)),
                       withVelocity: .slow, thenHoldForDuration: 0.3)
            settle()
            let moved = drafting.frame
            let still = close.frame
            let box = field.frame
            let keyboard = app.keyboards.firstMatch
            let keys = keyboard.exists ? keyboard.frame : .zero
            var bands: [(rows: ClosedRange<CGFloat>, runs: [ClosedRange<CGFloat>])] = []
            let kept = shot("ends-large-answering-line\(i)") { picture in
                bands = self.inkLines(in: visible, gap: 9, picture: picture)
                return true
            }
            note("reply-body \(i): card \(moved), cancel \(still), field \(box), keyboard \(keys), ink \(bands)")
            let shift = previous.minY - moved.minY
            check(shift > 8 && shift < visible.height, "overlapping views for reply line \(i): \(shift)")
            check(abs(moved.minX - start.minX) < 1 && abs(moved.height - start.height) < 1 && abs(moved.width - start.width) < 1,
                  "the same text scrolling for reply line \(i): \(start), \(moved)")
            check(abs(still.minX - cancel.minX) < 1 && abs(still.minY - cancel.minY) < 1,
                  "the × fixed beside reply line \(i): \(cancel), \(still)")
            check(keys.height > 0 && min(box.maxY, keys.minY) - box.minY >= 44 && abs(box.minY - visible.maxY - 8) < 1,
                  "the field still above the keyboard for reply line \(i): \(box), \(keys)")
            // Count ink in this line's own place in the moving text. Include separate
            // dots above letters. A whole line has clear space at both clipping edges.
            let expected = moved.minY + centre
            let ink = bands.filter { band in
                let middle = (band.rows.lowerBound + band.rows.upperBound) / 2
                return abs(middle - expected) < pitch / 2
            }
            let top = ink.first?.rows.lowerBound ?? visible.maxY
            let foot = ink.last?.rows.upperBound ?? visible.minY
            check(kept && top > visible.minY + 1 && foot < visible.maxY - 1 && foot - top >= pitch * 0.45,
                  "reply line \(i) in sight: \(visible), \(bands)")
            previous = moved
        }
        check(abs(previous.maxY - visible.maxY) < 2, "the foot of the reply in sight: \(previous), \(visible)")
    }

    /// Presses the part of `target` that is in sight, between the bar over the conversation
    /// and the box, long, until `then` appears: at AX5 a message is often taller than that,
    /// or above it, where the conversation is drawn down to it first.
    private func pressInSight(_ target: XCUIElement, until then: XCUIElement, _ what: String) {
        let window = app.windows.firstMatch
        func seen() -> CGRect {
            guard target.exists else { return .null }
            let top = app.navigationBars.firstMatch.frame.maxY + 8
            let foot = element("composer").frame.minY - 8
            return target.frame.intersection(CGRect(x: 0, y: top, width: window.frame.width, height: max(0, foot - top)))
        }
        // (At its end, clear of the messages of others, which stand at its start.)
        for _ in 0..<8 where seen().isNull || seen().height < 44 {
            window.coordinate(withNormalizedOffset: CGVector(dx: 0.95, dy: 0.4))
                .press(forDuration: 0.05, thenDragTo: window.coordinate(withNormalizedOffset: CGVector(dx: 0.95, dy: 0.6)),
                       withVelocity: .slow, thenHoldForDuration: 0.3)
        }
        for _ in 0..<3 where !then.exists {
            notNowToSavingThePassword(seconds: 0)
            let part = seen()
            guard !part.isNull, part.height > 4 else { break }
            app.coordinate(withNormalizedOffset: .zero).withOffset(CGVector(dx: part.midX, dy: part.midY)).press(forDuration: 1)
            _ = then.waitForExistence(timeout: 8)
        }
        XCTAssertTrue(then.waitForExistence(timeout: 10), what)
    }

    /// The lines of dark ink (words) in `rect` (in points from the screen's top left), from
    /// one picture of the screen, from the top down: each band of rows with ink in it, from
    /// where it begins to where it ends, with the runs of ink along it as `inkRuns` has them
    /// (ink less than `gap` apart is one run: the letters of a word; a space between words is
    /// wider at the largest size of text).
    private func inkLines(in rect: CGRect, gap: CGFloat, picture: XCUIScreenshot? = nil) -> [(rows: ClosedRange<CGFloat>, runs: [ClosedRange<CGFloat>])] {
        guard let image = (picture ?? XCUIScreen.main.screenshot()).image.cgImage else { return [] }
        let scale = CGFloat(image.width) / app.windows.firstMatch.frame.width
        let x0 = max(0, Int(rect.minX * scale)), x1 = min(image.width, Int(rect.maxX * scale))
        let y0 = max(0, Int(rect.minY * scale)), y1 = min(image.height, Int(rect.maxY * scale))
        guard x1 > x0, y1 > y0, let part = image.cropping(to: CGRect(x: x0, y: y0, width: x1 - x0, height: y1 - y0)) else { return [] }
        let (width, height) = (part.width, part.height)
        var bytes = [UInt8](repeating: 0, count: width * height * 4)
        let drawn: Bool = bytes.withUnsafeMutableBytes { buffer in
            guard let context = CGContext(data: buffer.baseAddress, width: width, height: height, bitsPerComponent: 8,
                                          bytesPerRow: width * 4, space: CGColorSpaceCreateDeviceRGB(),
                                          bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue) else { return false }
            context.draw(part, in: CGRect(x: 0, y: 0, width: width, height: height))
            return true
        }
        guard drawn else { return [] }
        func dark(_ x: Int, _ y: Int) -> Bool {
            let at = (y * width + x) * 4
            return Colour(red: Int(bytes[at]), green: Int(bytes[at + 1]), blue: Int(bytes[at + 2])).dark
        }
        // (The bands: rows with ink in them, next to each other.)
        var bands: [ClosedRange<Int>] = []
        for y in 0..<height where (0..<width).contains(where: { dark($0, y) }) {
            if let last = bands.last, last.upperBound == y - 1 {
                bands[bands.count - 1] = last.lowerBound...y
            } else {
                bands.append(y...y)
            }
        }
        return bands.map { band in
            var runs: [ClosedRange<Int>] = []
            for x in 0..<width where band.contains(where: { dark(x, $0) }) {
                if let last = runs.last, CGFloat(x - last.upperBound) < gap * scale {
                    runs[runs.count - 1] = last.lowerBound...x
                } else {
                    runs.append(x...x)
                }
            }
            let point = { (pixel: Int, from: Int) in CGFloat(from + pixel) / scale }
            return (rows: point(band.lowerBound, y0)...point(band.upperBound + 1, y0),
                    runs: runs.map { point($0.lowerBound, x0)...point($0.upperBound + 1, x0) })
        }
    }

    // Signing in, the lock, the settings and their pages in the theme's roles (design
    // step 9d), pictured in light, dark and black as `step9d-<what>-<look>`, before and after.

    /// Accessibility can already see the answers while the sheet still looks empty.
    /// Wait for both ends of the filled button to stand out against the margin. Leave
    /// its words out of that decision and measure them once, in the picture kept.
    private func verificationPicture(_ look: String) async throws {
        let name = "step9d-verification-emoji-\(look)"
        guard auditing else {
            shot(name)
            return
        }
        let id = "verification-match"
        let button = app.buttons[id]
        let until = Date().addingTimeInterval(10)
        var reason = ""
        repeat {
            reason = "no active button"
            if button.exists, button.isEnabled, button.isHittable {
                let frame = button.frame
                var captured: AuditScene?
                let saved = shot(name) { picture in
                    let scene = AuditScene(app, picture)
                    let image = picture.image
                    reason = "not in view or moving at \(frame)"
                    guard !frame.isEmpty, frame.maxX + 6 < image.size.width, scene.inSight(frame),
                          button.exists, button.isEnabled, button.isHittable, button.frame == frame else { return false }
                    let left = colour(at: CGPoint(x: frame.minX + 6, y: frame.midY), in: image)
                    let right = colour(at: CGPoint(x: frame.maxX - 6, y: frame.midY), in: image)
                    let margin = colour(at: CGPoint(x: frame.maxX + 6, y: frame.midY), in: image)
                    reason = "ends \(left), \(right) against \(margin) at \(frame)"
                    guard left.red >= 0, right.red >= 0, margin.red >= 0,
                          left != margin, right != margin else { return false }
                    captured = scene
                    return true
                }
                if saved, let captured {
                    note("\(look) \(id): \(reason)")
                    checkPrimaryLabel(id, frame: frame, in: captured)
                    return
                }
            }
            try await Task.sleep(for: .milliseconds(250))
        } while Date() < until
        shot(name)
        XCTFail("\(look): \(id) did not appear in the picture: \(reason)")
    }

    /// The sign-in page, the lock, the settings' list and its pages, and
    /// parental control in each look, each started anew in it: words in the quiet role in
    /// the theme's on-surface-variant, not iOS's paler grey (one's Matrix ID, the step of a QR
    /// sign-in), and the wordmark in headline medium. First, while this device is not yet
    /// verified: the sign-in page and the first step of a QR sign-in, the security screen
    /// with its hints, the card that starts over with a new identity and the emoji compared
    /// with another device, and the lock's code being chosen (two that differ). Then, with
    /// the device verified and the lock on: the lock's screen, the rooms with one's name
    /// over them, the account's page, one's status, a new recovery key shown, another
    /// password (two that differ), an email address to add, the settings, parental control's
    /// code in its steps and set, and the devices.
    func testTheAccountsPagesInEachLook() async throws {
        // (Every look pictured, even where something before it was not as it should be.)
        continueAfterFailure = true
        let lab = try Lab()
        let run = Lab.run
        let me = "ivy\(run)"
        let looks = ["light", "dark", "black"]

        // The sign-in page, with nobody signed in, and the first step of a QR sign-in.
        for look in looks {
            app.terminate()
            app.launchArguments = ["--forget-everything", "--mute", "-brightness", look]
            app.launch()
            XCTAssertTrue(app.textFields["server"].waitForExistence(timeout: 30), "\(look): the sign-in form")
            let mark = app.staticTexts["Smaltino"].firstMatch
            settle()
            shot("step9d-sign-in-\(look)")
            // (Headline medium, 28 points of weight 400: some 106 wide in Roboto, where the
            // large title's 34 of 600 was some 130.)
            check(mark.exists && mark.frame.width < 120, "\(look): the wordmark in headline medium, \(mark.frame.width) wide")
            tap(app.buttons["sign-in-qr"], until: element("qr-stage"), "\(look): a QR sign-in")
            settle()
            shot("step9d-qr-\(look)")
            checkPrimaryLabel("qr-scan")
            quietInk(element("qr-stage"), day: look == "light", "\(look): the step of a QR sign-in")
            app.buttons["qr-cancel"].tap()
            XCTAssertTrue(element("qr-stage").waitForNonExistence(timeout: 10), "\(look): the QR sign-in, left")
        }

        // The account's first device, which vouches for itself, with a recovery key; this one
        // signed in on the app, not verified yet.
        let mine = try await lab.register(me, "ivy-secret-1")
        let first = try await Peer.signIn(lab, me, "ivy-secret-1")
        try await eventually("the first device to vouch for itself", seconds: 60) { first.security?.device == .verified }
        let key = try await first.client.newRecoveryKey()
        try await eventually("recovery to be set up", seconds: 60) { first.security?.recovery == .enabled }
        app.terminate()
        app.launchArguments = ["--forget-everything", "--mute"]
        signIn(lab, me, "ivy-secret-1", device: .later)
        XCTAssertTrue(element("notice Verify").waitForExistence(timeout: 60), "word that this device is not verified")

        let unverified = showing("This device is not verified yet.")
        for (n, look) in looks.enumerated() {
            relaunch(in: look)
            openSettings("security")
            tap(element("security"), until: unverified, "\(look): the security screen, not verified")
            reach(element("reset-identity"), "\(look): the way to start over")
            settle()
            shot("step9d-security-unverified-\(look)")

            // Starting over, begun: the password asked for on a card of its own. Left there.
            element("reset-identity").tap()
            let starting = app.alerts.buttons["reset-start"].firstMatch
            XCTAssertTrue(starting.waitForExistence(timeout: 10), "\(look): starting over, asked")
            starting.tap()
            let password = app.secureTextFields["reset-password"]
            XCTAssertTrue(password.waitForExistence(timeout: 30), "\(look): the password asked for, on its card")
            settle()
            shot("step9d-security-reset-\(look)")
            if look == "black" { onBlacksRaised(at: password.frame.midY, x: 24, "\(look): the card that starts over") }
            app.buttons["Cancel"].firstMatch.tap()
            XCTAssertTrue(password.waitForNonExistence(timeout: 15), "\(look): starting over, left")

            // Emoji compared with the first device; that they do not match, said.
            reach(element("verify-with-device"), "\(look): the way to verify with another device")
            element("verify-with-device").tap()
            XCTAssertTrue(element("verification-waiting").waitForExistence(timeout: 30), "\(look): word to accept on the other device")
            try await eventually("\(look): the request at the first device") {
                if case .requested = first.verification { return true }
                return false
            }
            try await first.client.acceptVerification()
            XCTAssertTrue(element("verification-compare").waitForExistence(timeout: 30), "\(look): the emoji")
            settle()
            try await verificationPicture(look)
            element("verification-no-match").tap()
            try await eventually("\(look): the verification called off at the first device") {
                if case .cancelled = first.verification { return true }
                return false
            }
            await first.client.endVerification()
            // (Its word that it was called off closed here too, back to what verifies. Its
            // "Close" has no name of its own; the security screen's and the account's do.)
            let over = app.buttons.matching(NSPredicate(format: "label == 'Close' AND NOT (identifier ENDSWITH '-close')")).firstMatch
            XCTAssertTrue(over.waitForExistence(timeout: 30), "\(look): word that the verification was called off")
            tap(over, until: element("verify-with-device"), "\(look): the verification called off, closed")
            app.buttons["security-close"].tap()
            XCTAssertTrue(app.buttons["security-close"].waitForNonExistence(timeout: 10), "\(look): the security screen, gone")

            // The lock's code, chosen twice and not the same; the last time chosen for good.
            // (On the page behind that screen, under the way to it.)
            let lock = toggle("app-lock")
            clearOfTheFoot(lock)
            lock.coordinate(withNormalizedOffset: CGVector(dx: 0.92, dy: 0.5)).tap()
            enterWithKeyboard("1234", in: secureField("lock-new-code", look))
            app.buttons["lock-next"].tap()
            enterWithKeyboard("1243", in: secureField("lock-new-code-again", look))
            app.buttons["lock-next"].tap()
            XCTAssertTrue(element("lock-differ").waitForExistence(timeout: 10), "\(look): told the two differ")
            settle()
            shot("step9d-lock-code-\(look)")
            if n == looks.count - 1 {
                enterWithKeyboard("1234", in: secureField("lock-new-code", look))
                app.buttons["lock-next"].tap()
                enterWithKeyboard("1234", in: secureField("lock-new-code-again", look))
                app.buttons["lock-next"].tap()
                try await eventually("\(look): the lock on") { self.isOn(lock) }
            } else {
                app.buttons["cancel"].tap()
                XCTAssertTrue(app.buttons["lock-next"].waitForNonExistence(timeout: 10), "\(look): the lock's sheet, gone")
            }
            closeAccount()
        }

        // Verified with the recovery key.
        openSettings("security")
        tap(element("security"), until: unverified, "the security screen, to verify")
        let entry = element("recovery-key-entry")
        reach(entry, "the field for the key")
        entry.tap()
        entry.typeText(key)
        reach(element("verify-with-key"), "the way to verify with the key")
        element("verify-with-key").tap()
        XCTAssertTrue(element("device-verified").waitForExistence(timeout: 60), "this device verified")
        app.buttons["security-close"].tap()
        XCTAssertTrue(app.buttons["security-close"].waitForNonExistence(timeout: 10), "the security screen, gone")
        closeAccount()

        var codeSet = false
        for look in looks {
            relaunch(in: look, lock: "1234")
            let day = look == "light"
            settle()
            shot("step9d-rooms-\(look)")

            // The account's page: one's name, and one's Matrix ID in the quiet role.
            openSettings("account")
            settle()
            shot("step9d-account-\(look)")
            quietInk(app.staticTexts[mine.userId].firstMatch, day: day, "\(look): one's Matrix ID")
            tap(element("own-status"), until: app.buttons["save-status"], "\(look): one's status")
            settle()
            statusAudienceInSight("in \(look)")
            shot("step9d-status-\(look)")
            app.buttons["cancel"].tap()
            XCTAssertTrue(app.buttons["save-status"].waitForNonExistence(timeout: 10), "\(look): the status's sheet, gone")

            // A new recovery key, shown.
            openSettings("security")
            tap(element("security"), until: element("device-verified"), "\(look): the security screen, verified")
            reach(element("new-recovery-key"), "\(look): the way to a new recovery key")
            element("new-recovery-key").tap()
            XCTAssertTrue(element("recovery-key").waitForExistence(timeout: 60), "\(look): the new key, shown")
            settle()
            shot("step9d-security-key-\(look)")
            checkPrimaryLabel("I have saved it")
            if look == "black" { onBlacksRaised(at: element("recovery-key").frame.midY, x: 22, "\(look): the new key's ground") }
            app.buttons["I have saved it"].tap()
            app.buttons["security-close"].tap()
            XCTAssertTrue(app.buttons["security-close"].waitForNonExistence(timeout: 10), "\(look): the security screen, gone")

            // Another password, given twice and not the same.
            openSettings("account")
            let changing = element("change-password")
            reach(changing, "\(look): the way to another password")
            tap(changing, until: app.secureTextFields["password-old"], "\(look): the sheet for another password")
            enterWithKeyboard("ivy-secret-1", in: app.secureTextFields["password-old"])
            enterWithKeyboard("glaze-and-fire", in: app.secureTextFields["password-new"])
            enterWithKeyboard("glaze-and-fir", in: app.secureTextFields["password-again"])
            XCTAssertTrue(element("password-differ").waitForExistence(timeout: 10), "\(look): told the two differ")
            settle()
            shot("step9d-change-password-\(look)")
            app.buttons["cancel"].tap()
            XCTAssertTrue(app.secureTextFields["password-old"].waitForNonExistence(timeout: 10), "\(look): the sheet, gone")
            // An email address to add, where the server has them (under the account's rows).
            reach(element("delete-account"), "\(look): the account's rows")
            if element("add-email").waitForExistence(timeout: 5) {
                reach(element("add-email"), "\(look): the way to add an email address")
                tap(element("add-email"), until: element("email-address"), "\(look): the sheet to add an email address")
                settle()
                shot("step9d-add-email-\(look)")
                app.buttons["cancel"].tap()
                XCTAssertTrue(element("email-address").waitForNonExistence(timeout: 10), "\(look): the sheet, gone")
            }

            // The settings: their list, and where the typefaces are chosen.
            closeAccount()
            openSettings()
            settle()
            shot("step9d-settings-top-\(look)")
            openSettings("appearance")
            reach(element("font-chat"), "\(look): the typefaces")
            settle()
            shot("step9d-settings-\(look)")

            // Parental control's code, in its steps, and set; what it does, under it.
            openSettings("parental")
            let way = element(codeSet ? "parental-change-code" : "parental-setup")
            reach(way, "\(look): the way to a code for parental control")
            clearOfTheFoot(way)
            way.tap()
            for field in ["parental-new-code", "parental-new-code-again"] {
                let box = secureField(field, look)
                if field == "parental-new-code" {
                    settle()
                    shot("step9d-parental-step-\(look)")
                }
                enterWithKeyboard("24680", in: box)
                app.buttons[field == "parental-new-code" ? "parental-next" : "parental-set-code"].tap()
            }
            XCTAssertTrue(element("parental-code-set").waitForExistence(timeout: 30), "\(look): the code set")
            codeSet = true
            settle()
            shot("step9d-parental-code-set-\(look)")
            app.buttons["parental-done"].tap()
            XCTAssertTrue(element("parental-code-set").waitForNonExistence(timeout: 15), "\(look): the code's sheet, gone")
            reach(element("parental-means"), "\(look): what parental control does")
            settle()
            shot("step9d-parental-\(look)")

            // The devices: this one and the first, which the account vouches for.
            closeAccount()
            openSettings("devices")
            XCTAssertTrue(element("devices current").waitForExistence(timeout: 60), "\(look): the devices")
            XCTAssertTrue(element("device \(first.client.deviceId())").waitForExistence(timeout: 60), "\(look): the first device, listed")
            settle()
            shot("step9d-devices-\(look)")
            checkPrimaryLabel("link-device-open")
            closeAccount()
        }
    }

    /// On black, a sheet's ground is the page's black all the way down: under the keyboard and
    /// over the foot of the screen too. It was drawn only down to the keyboard's top and to the
    /// foot's safe area, and under it iOS's own ground of a sheet showed: its dark grey
    /// (#1C1C1E), or half up its glass, with an edge across the screen where the black ended
    /// (step9d's pictures of the card that starts over and of the lock's code chosen twice and
    /// not the same, and the security screen at 840 points down). The keyboard for a password
    /// or a code is left out of a picture of the screen, so the ground where it stands is to
    /// be seen there; on the screen it shows beside the keyboard's round corners, and while
    /// the keyboard comes and goes.
    func testOnBlackASheetsGroundGoesOnUnderTheKeyboard() async throws {
        // (Each place measured, even where one before it was not as it should be.)
        continueAfterFailure = true
        let lab = try Lab()
        let run = Lab.run
        let me = "una\(run)"
        // The account's first device, which vouches for itself, with a recovery key; this one
        // signed in on the app, not verified yet, so that it may start over.
        try await lab.register(me, "una-secret-1")
        let first = try await Peer.signIn(lab, me, "una-secret-1")
        try await eventually("the first device to vouch for itself", seconds: 60) { first.security?.device == .verified }
        _ = try await first.client.newRecoveryKey()
        try await eventually("recovery to be set up", seconds: 60) { first.security?.recovery == .enabled }
        app.terminate()
        app.launchArguments = ["--forget-everything", "--mute"]
        signIn(lab, me, "una-secret-1", device: .later)
        XCTAssertTrue(element("notice Verify").waitForExistence(timeout: 60), "word that this device is not verified")
        relaunch(in: "black")

        // The security screen, before starting over: black down to the foot of the screen.
        openSettings("security")
        tap(element("security"), until: showing("This device is not verified yet."), "the security screen, not verified")
        // Its head too, beside the cross and below the sheet's round corner.
        settle()
        shot("sheet-ground-head-black")
        let close = app.buttons["security-close"].frame
        blackDown(at: 8, from: close.midY, to: close.maxY + 24, "the security screen's head")
        let reset = element("reset-identity")
        reach(reset, "the way to start over")
        settle()
        shot("sheet-ground-security-black")
        blackDown(at: 8, from: reset.frame.maxY + 8, to: app.windows.firstMatch.frame.maxY - 1, "the security screen's foot")

        // Starting over, begun: the password asked for on its card, with the keyboard.
        reset.tap()
        let starting = app.alerts.buttons["reset-start"].firstMatch
        XCTAssertTrue(starting.waitForExistence(timeout: 10), "starting over, asked")
        starting.tap()
        let password = app.secureTextFields["reset-password"]
        XCTAssertTrue(password.waitForExistence(timeout: 30), "the password asked for, on its card")
        var keyboard = try await keyboardAtRest("the password's keyboard")
        shot("sheet-ground-reset-black")
        blackDown(at: 8, from: password.frame.minY, to: keyboard.minY + 100, keyboard: keyboard, "the card that starts over")
        app.buttons["Cancel"].firstMatch.tap()
        XCTAssertTrue(password.waitForNonExistence(timeout: 15), "starting over, left")
        app.buttons["security-close"].tap()
        XCTAssertTrue(app.buttons["security-close"].waitForNonExistence(timeout: 10), "the security screen, gone")

        // The lock's code, chosen twice and not the same: the sheet half up, with the keyboard.
        // (On the page behind that screen, under the way to it.)
        let lock = toggle("app-lock")
        clearOfTheFoot(lock)
        lock.coordinate(withNormalizedOffset: CGVector(dx: 0.92, dy: 0.5)).tap()
        enterWithKeyboard("1234", in: secureField("lock-new-code", "black"))
        app.buttons["lock-next"].tap()
        enterWithKeyboard("1243", in: secureField("lock-new-code-again", "black"))
        app.buttons["lock-next"].tap()
        XCTAssertTrue(element("lock-differ").waitForExistence(timeout: 10), "told the two differ")
        let code = secureField("lock-new-code", "black")
        keyboard = try await keyboardAtRest("the code's keyboard")
        shot("sheet-ground-lock-code-black")
        // (Inside the sheet, which stands in from the screen's sides, and outside its field.)
        let sheet = drawn(app.navigationBars["Choose a code"])
        blackDown(at: sheet.edge + 6, from: code.frame.maxY + 4, to: keyboard.minY + 100, keyboard: keyboard,
                  "the lock's code, chosen twice and not the same")
        app.buttons["cancel"].tap()
        XCTAssertTrue(app.buttons["lock-next"].waitForNonExistence(timeout: 10), "the lock's sheet, gone")
    }

    /// The keyboard's frame once it has come up and stands still (two looks half a second
    /// apart the same).
    private func keyboardAtRest(_ what: String) async throws -> CGRect {
        let keyboard = app.keyboards.firstMatch
        XCTAssertTrue(keyboard.waitForExistence(timeout: 15), "\(what): up")
        var before = keyboard.frame
        try await eventually("\(what): at rest", seconds: 10) {
            try await Task.sleep(for: .milliseconds(500))
            let now = keyboard.frame
            defer { before = now }
            return now == before && now.height > 100
        }
        settle()
        return keyboard.frame
    }

    /// That the screen is black (the page's ground on black, give or take a picture's noise)
    /// all down the line `x` points in from its edge, from `top` to `bottom` points down, in
    /// one picture of it. Where it is not, the first point down that is not is said, beside
    /// where the keyboard's top is.
    private func blackDown(at x: CGFloat, from top: CGFloat, to bottom: CGFloat, keyboard: CGRect? = nil, _ what: String,
                           file: StaticString = #filePath, line: UInt = #line) {
        guard let image = XCUIScreen.main.screenshot().image.cgImage else { return XCTFail("\(what): no picture", file: file, line: line) }
        let scale = CGFloat(image.width) / app.windows.firstMatch.frame.width
        let down = column(of: image, at: Int(x * scale))
        let rows = max(0, Int(top * scale))..<max(0, min(Int(bottom * scale), down.count))
        let lit = rows.first { max(down[$0].red, down[$0].green, down[$0].blue) > 6 }
        let said = lit.map { "not from \(CGFloat($0) / scale), \(down[$0].red),\(down[$0].green),\(down[$0].blue)" } ?? "all of it"
        let keys = keyboard.map { "the keyboard \($0)" } ?? "no keyboard"
        note("\(what): black \(x) in, from \(top) to \(bottom): \(said); \(keys)")
        check(lit == nil, "\(what): black \(x) points in, from \(top) to \(bottom): \(said); \(keys)", file: file, line: line)
    }

    /// The app started again in `look` (light, dark or black), still signed in; with the lock
    /// on, its screen pictured (`step9d-lock-<look>`) and opened with `code`. At the rooms.
    private func relaunch(in look: String, lock code: String? = nil) {
        app.terminate()
        app.launchArguments = ["--mute", "-brightness", look]
        app.launch()
        if let code {
            let locked = element("app-locked")
            XCTAssertTrue(locked.waitForExistence(timeout: 60), "\(look): the lock's screen")
            settle()
            shot("step9d-lock-\(look)")
            enterWithKeyboard(code, in: secureField("lock-code", look))
            XCTAssertTrue(locked.waitForNonExistence(timeout: 15), "\(look): open")
        }
        XCTAssertTrue(app.buttons["account"].waitForExistence(timeout: 60), "\(look): the rooms")
    }

    /// The field for a code that the tests know as `id`, once it is there.
    private func secureField(_ id: String, _ look: String) -> XCUIElement {
        let field = app.secureTextFields[id]
        XCTAssertTrue(field.waitForExistence(timeout: 30), "\(look): the field \(id)")
        return field
    }

    /// That `words` are in the quiet role, the theme's on-surface-variant (#474747 by day,
    /// #C6C6C6 by night), and not iOS's paler grey (its secondary label: some #8A8A8E on white
    /// by day, some #8D8D93 by night): by day some point of them darker than iOS's grey ever
    /// is, by night some point lighter.
    private func quietInk(_ words: XCUIElement, day: Bool, _ what: String, file: StaticString = #filePath, line: UInt = #line) {
        guard words.waitForExistence(timeout: 10) else { return XCTFail("\(what): not there", file: file, line: line) }
        let inked = anyPixel(in: words.frame) { day ? max($0.red, $0.green, $0.blue) < 0x6A : min($0.red, $0.green, $0.blue) > 0xB0 }
        check(inked, "\(what): in the quiet role (on-surface-variant), not iOS's grey", file: file, line: line)
    }

    /// That a card the security screen draws itself (the one that starts over, a new recovery
    /// key's ground) is, on black, black's raised surface (Palette.raised, 0x11: a grey of no
    /// colour, give or take a picture's noise) as every card of the app's own is there, and
    /// not iOS's dark grey (#1C1C1E, #2C2C2E: a touch of blue); the page beside it pure black.
    /// `x` points in from the screen's edge (within the card's own padding), on the line `y`
    /// points down; the page 8 in. (The design sweep, dsrest.)
    private func onBlacksRaised(at y: CGFloat, x: CGFloat, _ what: String, file: StaticString = #filePath, line: UInt = #line) {
        let page = pixel(at: CGPoint(x: 8, y: y))
        let card = pixel(at: CGPoint(x: x, y: y))
        let said = { (colour: Colour?) in colour.map { "\($0.red),\($0.green),\($0.blue)" } ?? "none" }
        note("\(what): the page \(said(page)), the card \(said(card))")
        let black = page.map { max($0.red, $0.green, $0.blue) <= 2 } ?? false
        let raised = card.map { [$0.red, $0.green, $0.blue].allSatisfy { (14...20).contains($0) } && abs($0.blue - $0.red) <= 1 } ?? false
        check(black && raised, "\(what): on black's raised surface (0x11), not iOS's dark grey: the page \(said(page)), the card \(said(card))",
              file: file, line: line)
    }

    func testTheRoomsSettingsAndTheFormsThatChoose() async throws {
        let lab = try Lab()
        let run = Lab.run
        let ada = try await lab.register("ada\(run)", "ada-secret-1", signedIn: true)
        let pia = try await lab.register("pia\(run)", "pia-secret-1", signedIn: true)
        // Hers, with Ada in it, not encrypted (so that it can be); and a space to put rooms in.
        let kiln = try await pia.createRoom(named: "Kiln club", invite: [ada.userId])
        try await ada.join(kiln)
        try await ada.send("The kiln is at 1200 degrees", to: kiln)
        _ = try await pia.createSpace(named: "Pottery", children: [])

        signIn(lab, "pia\(run)", "pia-secret-1")
        let room = app.buttons["room Kiln club"]
        XCTAssertTrue(room.waitForExistence(timeout: 60), "the room in the list")
        tap(room, until: element("composer"), "the conversation")

        // The room's settings, a page of its info.
        touch(app.buttons["room-title"], until: element("people-row"), "the room's info")
        reach(element("room-settings"), "the way to its settings")
        touch(element("room-settings"), until: element("joining-invited"), "its settings")
        settle()
        shot("settings-room")
        let joining = ["joining-invited", "joining-anyone", "joining-asking"]
        for id in joining { actionRow(id, least: true) }
        inLine(joining, "who may join")
        header("Who may join", "joining-head", at: measured["joining-invited"].map { $0.drawing - 12 })
        reach(element("room-listed"), "whether it is listed")
        settle()
        shot("settings-room-address")
        let address = element("room-address")
        if there(address, "the address's field") {
            let field = address.frame.minX
            switchRow("room-listed", "Listed in the server's room directory", words: field, least: 56)
            header("Address", "address-head", at: field)
            actionRow("encrypt-room", drawingAt: field)
        }
        // (Where the fields begin on a page of settings, for the roles' page, which has no address.)
        let fieldAt = address.exists ? address.frame.minX : nil
        back()
        // What it takes to do each thing: a page of its own, as Element X has it.
        reach(element("room-roles"), "the way to its roles")
        touch(element("room-roles"), until: element("level-settings"), "what it takes to do each thing")
        settle()
        shot("settings-room-levels")
        header("Who may…", "levels-head", at: fieldAt)
        back()

        // Exporting it: as what, and of when.
        reach(element("export-room"), "the way to export it")
        touch(element("export-room"), until: element("export-text"), "the choices of an export")
        settle()
        shot("settings-export")
        let exporting = ["export-text", "export-json", "export-period-all", "export-period-some"]
        for id in exporting { actionRow(id, least: true) }
        inLine(exporting, "the export's choices")
        header("Period", "period-head", at: measured["export-period-all"].map { $0.drawing - 12 })
        app.buttons["cancel"].tap()
        XCTAssertTrue(element("export-text").waitForNonExistence(timeout: 10), "the choices, gone")
        back()
        XCTAssertTrue(element("composer").waitForExistence(timeout: 30), "the conversation again")

        // A poll: whether several answers may be chosen, and when the results show.
        openAttachPanel(until: element("attach-poll"), "what can be attached")
        element("attach-poll").tap()
        XCTAssertTrue(app.buttons["poll-ask"].waitForExistence(timeout: 10), "the poll's form")
        settle()
        shot("settings-poll")
        let question = element("poll-question")
        if there(question, "the question's field") {
            switchRow("poll-several", "Several answers may be chosen", words: question.frame.minX, least: 56, turned: true)
            switchRow("poll-hidden", "Results only when the poll has ended", words: question.frame.minX)
        }
        app.navigationBars["Poll"].buttons["Cancel"].tap()
        XCTAssertTrue(app.buttons["poll-ask"].waitForNonExistence(timeout: 10), "the poll's form, gone")

        // An emoji of one's own: for whom, and as what.
        tap(element("emoji-button"), until: element("add-emoji"), "the way to add one")
        tap(element("add-emoji"), until: element("emoji-picture-pick"), "the question")
        // (Whose the room's pack is, the server says a moment later.)
        let roomPack = XCTNSPredicateExpectation(predicate: NSPredicate(format: "isEnabled == true"), object: app.buttons["emoji-room"])
        _ = XCTWaiter().wait(for: [roomPack], timeout: 10)
        settle()
        shot("settings-add-emoji")
        let emoji = ["emoji-mine", "emoji-room", "emoji-only", "emoji-both"]
        for id in emoji { actionRow(id, least: true) }
        inLine(emoji, "the emoji's choices")
        header("For whom", "for-whom-head", at: measured["emoji-mine"].map { $0.drawing - 12 })
        header("As", "as-head", at: measured["emoji-only"].map { $0.drawing - 12 })
        app.navigationBars["Add emoji"].buttons["Cancel"].tap()
        XCTAssertTrue(element("emoji-picture-pick").waitForNonExistence(timeout: 10), "the question, gone")
        if element("tab-Emoji").exists { element("emoji-button").tap() }
        back()

        // A new room: in which space, whether it is public (and its address), and whether it
        // is encrypted.
        start("room")
        let name = element("room-name")
        XCTAssertTrue(name.waitForExistence(timeout: 30), "the room's name")
        XCTAssertTrue(element("in-space").waitForExistence(timeout: 30), "the space to put it in")
        // (The keyboard away, which lies over the rest of the form.)
        enterWithKeyboard("\n", in: name)
        settle()
        shot("settings-new-room")
        switchRow("encrypted", "End-to-end encrypted", words: name.frame.minX)
        header("Room name", "room-name-head", at: name.frame.minX)
        // Public: its address under it, headed as the name is, the server's part after it.
        switchRow("public-room", "Public room", words: name.frame.minX, turned: true)
        let publicRoom = app.switches["public-room"]
        publicRoom.coordinate(withNormalizedOffset: CGVector(dx: 0, dy: 0.5)).withOffset(CGVector(dx: 30, dy: 0)).tap()
        XCTAssertTrue(element("room-address").waitForExistence(timeout: 10), "the address of a public room")
        settle()
        shot("settings-new-room-public")
        header("Address", "room-address-head", at: name.frame.minX)
        // Made from the sheet's bar, at its end.
        inTheBar(app.buttons["create-room"], wayOut: app.buttons["cancel"], "creating the room")
        app.buttons["cancel"].tap()
        XCTAssertTrue(name.waitForNonExistence(timeout: 10), "the form, gone")

        // A new space, the same.
        start("space")
        let spaceName = element("space-name")
        XCTAssertTrue(spaceName.waitForExistence(timeout: 30), "the space's name")
        enterWithKeyboard("Glazes\n", in: spaceName)
        settle()
        shot("settings-new-space")
        inTheBar(app.buttons["create-space"], wayOut: app.buttons["cancel"], "creating the space")
        app.buttons["cancel"].tap()
        XCTAssertTrue(spaceName.waitForNonExistence(timeout: 10), "the space's form, gone")

        // What parental control allows: the room and Ada, each with a box at its end.
        openSettings("parental")
        setParentalCode()
        let choose = element("parental-choose")
        reach(choose, "the way to what is allowed")
        clearOfTheFoot(choose)
        tap(choose, until: element("allow \(kiln)"), "what can be allowed")
        let allowKiln = element("allow \(kiln)")
        let allowAda = element("allow \(ada.userId)")
        XCTAssertTrue(allowAda.waitForExistence(timeout: 30), "Ada listed")
        allowKiln.tap()
        chosen(allowKiln, "the room ticked")
        // (Their pictures settled.)
        Thread.sleep(forTimeInterval: 1.5)
        shot("settings-allowed")
        var pictures: [CGFloat] = []
        for (row, what) in [(allowKiln, "the room"), (allowAda, "Ada")] {
            rowHeight(row, high: 72, what)
            // Its picture at its start, its words 16 after it.
            let begins = drawingBegins(row) ?? -1
            note("\(what): its picture from \(begins)")
            pictures.append(begins)
            if checking { words(in: row, past: begins + 42, at: begins + 56, what) }
        }
        check(abs(pictures[0] - pictures[1]) < 1.5, "the pictures in line: \(pictures)")
        check(allowKiln.isSelected && !allowAda.isSelected, "the room allowed, Ada not")
        app.buttons["cancel"].tap()
        XCTAssertTrue(allowKiln.waitForNonExistence(timeout: 10), "what can be allowed, gone")
    }

    /// Whether the looks are checked as well as shown (false only to take pictures of the
    /// look before it).
    private let checking = true

    // MARK: - Measures

    /// The error colour and the primary, as the light theme has them (Theme.swift).
    private let error = Colour(red: 0xBA, green: 0x1A, blue: 0x1A)
    private let primary = Colour(red: 0x7E, green: 0x57, blue: 0x0F)

    /// The selection count is inside the bar. Leave room for its padding and the
    /// glass edge, and for the navigation bar at the top of the list.
    private func clearOfBar(_ frame: CGRect, in window: CGRect, above count: CGRect) -> Bool {
        window.contains(frame) && frame.minY > window.minY + 140 && frame.maxY < count.minY - 24
    }

    /// Either device can come first. At AX5 a long drag can take Verify from
    /// behind the selection bar straight under the navigation bar. Once the
    /// row is known, move a short way at a time and check again after each drag.
    private func bringVerifyIntoView(_ verify: XCUIElement, above count: XCUIElement, including row: XCUIElement? = nil) {
        let window = app.windows.firstMatch
        func frame() -> CGRect {
            let button = verify.frame
            return row.map { $0.frame.union(button) } ?? button
        }
        let until = Date().addingTimeInterval(30)
        var up = true
        var unseen = 0
        repeat {
            notNowToSavingThePassword(seconds: 0)
            guard count.exists else { return XCTFail("the device selection bar disappeared") }
            let bar = count.frame
            let known = verify.exists && (row?.exists ?? true)
            if known {
                let bounds = frame()
                if clearOfBar(bounds, in: window.frame, above: bar), verify.isEnabled, verify.isHittable { return }
                up = bounds.minY > window.frame.minY + 140
                unseen = 0
                note("moving Verify \(bounds) clear of the bar \(bar)")
            } else {
                // A lazy list can omit the other device altogether until scrolled back.
                if unseen == 4 {
                    up.toggle()
                    unseen = 0
                }
                unseen += 1
            }
            let middle = window.coordinate(withNormalizedOffset: CGVector(dx: 0, dy: 0.4))
                .withOffset(CGVector(dx: 8, dy: 0))
            let half: CGFloat = known ? 48 : 100
            let start = middle.withOffset(CGVector(dx: 0, dy: up ? half : -half))
            let end = middle.withOffset(CGVector(dx: 0, dy: up ? -half : half))
            start.press(forDuration: 0.05, thenDragTo: end, withVelocity: .slow, thenHoldForDuration: 0.3)
        } while Date() < until
        XCTAssertTrue(verify.exists && verify.isEnabled && verify.isHittable && count.exists && (row?.exists ?? true)
                      && clearOfBar(frame(), in: window.frame, above: count.frame), "a device's Verify")
    }

    /// What is asserted where the looks are checked; noted either way.
    /// Draws the page up under a finger, then down, until `element` is there to be touched,
    /// clear of the foot of the screen, as `reach` does but as far as a page at the largest
    /// size of text goes (`reach` stops after 24). Waits up to `seconds` for it to be listed
    /// first, where it may come late (a device the server has not told of yet).
    private func bringInto(_ element: XCUIElement, _ what: String, seconds: TimeInterval = 0) {
        let window = app.windows.firstMatch
        let there = { element.exists && element.isHittable && element.frame.midY < window.frame.maxY - 60 }
        let until = Date().addingTimeInterval(seconds)
        repeat {
            // (Clear of a bar at the foot, which takes the drags at this size: the devices' bar
            // of how many are chosen is a third of the screen. In the margin beside the cards,
            // 8 from the edge: a drag that began on a row that is a button, slowly, moved
            // nothing. Held still at the end: a flick went on past a button of 70 in a window
            // of the list of 460, and back past it again.)
            for (from, to) in [(0.55, 0.25), (0.25, 0.55)] {
                for _ in 0..<60 where !there() {
                    notNowToSavingThePassword(seconds: 0)
                    window.coordinate(withNormalizedOffset: CGVector(dx: 0, dy: from)).withOffset(CGVector(dx: 8, dy: 0))
                        .press(forDuration: 0.05,
                               thenDragTo: window.coordinate(withNormalizedOffset: CGVector(dx: 0, dy: to)).withOffset(CGVector(dx: 8, dy: 0)),
                               withVelocity: .default, thenHoldForDuration: 0.3)
                }
            }
        } while !there() && Date() < until
        if !there() { note("not reached: \(what), there \(element.exists)") }
        XCTAssertTrue(there(), what)
    }

    private func check(_ holds: Bool, _ what: String, file: StaticString = #filePath, line: UInt = #line) {
        if !holds { note("not so: \(what)") }
        if checking { XCTAssertTrue(holds, what, file: file, line: line) }
    }

    /// That `chips`, a row of them, are each 32 high, the first from `from` (where a card's
    /// words begin), each 8 after the one before.
    private func chips(_ chips: [XCUIElement], from: CGFloat, _ what: String, file: StaticString = #filePath, line: UInt = #line) {
        guard chips.allSatisfy({ there($0, what, file: file, line: line) }) else { return }
        let frames = chips.map(\.frame)
        note("\(what): chips at \(frames)")
        for frame in frames {
            check(abs(frame.height - 32) < 1, "\(what): a chip \(frame.height) high, not 32", file: file, line: line)
        }
        check(abs(frames[0].minX - from) < 2, "\(what): the chips from \(frames[0].minX), where the card's words begin (\(from))", file: file, line: line)
        for (before, after) in zip(frames, frames.dropFirst()) where abs(before.midY - after.midY) < 1 {
            check(abs(after.minX - before.maxX - 8) < 1, "\(what): the chips \(after.minX - before.maxX) apart, not 8", file: file, line: line)
        }
    }

    /// Something known by `id`, or before it was by its words: `label`.
    private func labelled(_ id: String, _ label: String) -> XCUIElement {
        app.descendants(matching: .any).matching(NSPredicate(format: "identifier == %@ OR label == %@", id, label)).firstMatch
    }

    /// That `row` is `high` points high (to within one), or at least `least`.
    private func rowHeight(_ row: XCUIElement, high: CGFloat? = nil, least: CGFloat? = nil, _ what: String,
                           file: StaticString = #filePath, line: UInt = #line) {
        guard row.waitForExistence(timeout: 10) else { return check(false, "\(what): not there", file: file, line: line) }
        let frame = row.frame
        note("\(what): \(frame.height) high, from \(frame.minX) to \(frame.maxX)")
        if let high { check(abs(frame.height - high) <= 1, "\(what) is \(frame.height) high, not \(high)", file: file, line: line) }
        if let least { check(frame.height >= least - 1, "\(what) is \(frame.height) high, under \(least)", file: file, line: line) }
    }

    /// Where the words of `row` begin: the leftmost ink along its first line, short of its end
    /// (where a switch or a chevron stands).
    private func wordsBegin(_ row: XCUIElement) -> CGFloat? {
        guard row.waitForExistence(timeout: 10) else { return nil }
        let frame = row.frame
        let runs = inkRuns(in: CGRect(x: frame.minX + 1, y: frame.minY + 6, width: frame.width - 90, height: 24))
        return runs.first?.lowerBound
    }

    /// Where the first thing drawn in `row` begins, along its middle: a picture of a colour
    /// not known beforehand.
    private func drawingBegins(_ row: XCUIElement) -> CGFloat? {
        let y = row.frame.midY
        let start = row.frame.minX + 1
        guard let ground = pixel(at: CGPoint(x: start, y: y)) else { return nil }
        return firstPixel(at: y, from: start) { ground.differs($0) }
    }

    /// That the setting known as `id` is one switch, the whole of its row (`title` first in what
    /// it says, then what that means), its words from `words` points from the screen's edge, at
    /// least `least` high; and, with `turned`, that a touch on its words turns it, and again back.
    private func switchRow(_ id: String, _ title: String, words: CGFloat, least: CGFloat = 72, turned: Bool = false,
                           file: StaticString = #filePath, line: UInt = #line) {
        let toggle = app.switches[id]
        guard found(toggle, id) else { return check(false, "\(id): no switch", file: file, line: line) }
        inSight(toggle, id)
        rowHeight(toggle, least: least, id, file: file, line: line)
        let frame = toggle.frame
        let begins = wordsBegin(toggle)
        note("\(id): says \"\(toggle.label)\"; its words from \(begins ?? -1), where \(words) was looked for")
        check(toggle.label.hasPrefix(title), "\(id): says \(toggle.label)", file: file, line: line)
        check(frame.width > 200 && frame.minX <= (begins ?? 0) + 1, "\(id): the switch is the whole row, \(frame)", file: file, line: line)
        check(begins.map { abs($0 - words) < 2 } == true, "\(id): its words from \(begins ?? -1), not \(words)", file: file, line: line)
        guard turned, checking else { return }
        // A touch on its words, not on the switch itself.
        for _ in 0..<2 {
            let before = toggle.value as? String ?? ""
            toggle.coordinate(withNormalizedOffset: CGVector(dx: 0, dy: 0.5)).withOffset(CGVector(dx: 30, dy: 0)).tap()
            let changed = XCTNSPredicateExpectation(predicate: NSPredicate(format: "value != %@", before), object: toggle)
            check(XCTWaiter().wait(for: [changed], timeout: 10) == .completed, "\(id): turned by a touch on its words", file: file, line: line)
        }
    }

    /// That the header `title` (known as `id`, or by its words) has its words `at` points from
    /// the screen's edge where that is known, and is in the primary colour.
    private func header(_ title: String, _ id: String, at: CGFloat?, file: StaticString = #filePath, line: UInt = #line) {
        // (By its name; before it had one, by its words.)
        let named = element(id)
        let heading = named.waitForExistence(timeout: checking ? 10 : 3) ? named
            : app.descendants(matching: .any).matching(NSPredicate(format: "label == %@", title)).firstMatch
        guard heading.waitForExistence(timeout: 5) else { return check(false, "\(title): no header", file: file, line: line) }
        inSight(heading, title)
        let frame = heading.frame
        let runs = inkRuns(in: CGRect(x: 0, y: frame.minY + 2, width: frame.maxX, height: max(frame.height - 4, 1)))
        note("header \(title): \(frame.height) high from \(frame.minY), its words from \(runs.first?.lowerBound ?? -1), where \(at ?? -1) was looked for")
        if runs.isEmpty { shot("settings-header-\(id)") }
        if let at {
            check(runs.first.map { abs($0.lowerBound - at) < 2 } == true, "\(title): its words from \(runs.first?.lowerBound ?? -1), not \(at)",
                  file: file, line: line)
        }
        check(anyPixel(in: frame.insetBy(dx: 0, dy: 2)) { primary.near($0) }, "\(title): in the primary colour", file: file, line: line)
    }

    /// Where the rows measured have the middle of their drawing and the start of their words.
    private var measured: [String: (drawing: CGFloat, words: CGFloat)] = [:]

    /// That the row known as `id` is a row of what can be done, or a choice: one line high (56
    /// points; at least that, `least`, where its words may wrap), a drawing (24) about its middle
    /// 12 after `drawingAt` where that is known, and its words 16 after the drawing.
    private func actionRow(_ id: String, drawingAt: CGFloat? = nil, least: Bool = false, file: StaticString = #filePath, line: UInt = #line) {
        actionRow(element(id), id, drawingAt: drawingAt, least: least, file: file, line: line)
    }

    private func actionRow(_ row: XCUIElement, _ id: String, drawingAt: CGFloat? = nil, least: Bool = false,
                           file: StaticString = #filePath, line: UInt = #line) {
        guard found(row, id) else { return check(false, "\(id): not there", file: file, line: line) }
        inSight(row, id)
        if least { rowHeight(row, least: 56, id, file: file, line: line) } else { rowHeight(row, high: 56, id, file: file, line: line) }
        let frame = row.frame
        let runs = inkRuns(in: CGRect(x: frame.minX + 2, y: frame.midY - 10, width: frame.width * 0.7, height: 20))
        guard runs.count >= 2 else { return check(false, "\(id): no drawing and words in it", file: file, line: line) }
        let (drawing, words) = (runs[0], runs[1])
        let middle = (drawing.lowerBound + drawing.upperBound) / 2
        note("\(id): its drawing from \(drawing.lowerBound) to \(drawing.upperBound), its words from \(words.lowerBound); the row from \(frame.minX)")
        if let drawingAt {
            check(abs(middle - (drawingAt + 12)) < 2, "\(id): its drawing about \(middle), not \(drawingAt + 12)", file: file, line: line)
        }
        check(drawing.upperBound - drawing.lowerBound < 30, "\(id): a drawing of \(drawing)", file: file, line: line)
        check(abs(words.lowerBound - middle - 28) < 2.5, "\(id): its words from \(words.lowerBound), its drawing about \(middle)",
              file: file, line: line)
        measured[id] = (middle, words.lowerBound)
    }

    /// That the rows of `ids`, measured, have their drawings and their words in line.
    private func inLine(_ ids: [String], _ what: String, file: StaticString = #filePath, line: UInt = #line) {
        let found = ids.compactMap { measured[$0] }
        note("\(what): drawings about \(found.map(\.drawing)), words from \(found.map(\.words))")
        guard found.count == ids.count, let first = found.first else { return check(false, "\(what): not all measured", file: file, line: line) }
        check(found.allSatisfy { abs($0.drawing - first.drawing) < 3 }, "\(what): drawings about \(found.map(\.drawing))", file: file, line: line)
        check(found.allSatisfy { abs($0.words - first.words) < 1.5 }, "\(what): words from \(found.map(\.words))", file: file, line: line)
    }

    /// That a device's row (a box, its name, its trust as a mark under it, and more under that)
    /// has its box where `box` was and its words where `words` were (the row of choosing all).
    private func markedRow(_ row: XCUIElement, _ what: String, box: (drawing: CGFloat, words: CGFloat)?, words: CGFloat?,
                           file: StaticString = #filePath, line: UInt = #line) {
        guard row.exists else { return check(false, "\(what): not there", file: file, line: line) }
        let frame = row.frame
        // (Its first line: the box stands at its top, beside the name.)
        let runs = inkRuns(in: CGRect(x: frame.minX + 2, y: frame.minY + 8, width: frame.width * 0.7, height: 22))
        note("\(what): along its first line \(runs.map { "\($0.lowerBound)-\($0.upperBound)" })")
        guard runs.count >= 2, let box, let words else { return check(false, "\(what): no box and words", file: file, line: line) }
        let middle = (runs[0].lowerBound + runs[0].upperBound) / 2
        check(abs(middle - box.drawing) < 3, "\(what): its box about \(middle), not \(box.drawing)", file: file, line: line)
        check(abs(runs[1].lowerBound - words) < 2, "\(what): its words from \(runs[1].lowerBound), not \(words)", file: file, line: line)
    }

    /// That the drawing and the words of the row known as `id` are in the error colour.
    private func danger(_ id: String, _ what: String, file: StaticString = #filePath, line: UInt = #line) {
        let row = element(id)
        guard row.exists else { return check(false, "\(what): not there", file: file, line: line) }
        let frame = row.frame
        let band = CGRect(x: frame.minX + 2, y: frame.midY - 10, width: frame.width * 0.7, height: 20)
        let runs = inkRuns(in: band)
        guard runs.count >= 2 else { return check(false, "\(what): no drawing and words in it", file: file, line: line) }
        func inError(_ run: ClosedRange<CGFloat>) -> Bool {
            anyPixel(in: CGRect(x: run.lowerBound, y: band.minY, width: run.upperBound - run.lowerBound, height: band.height)) { error.near($0) }
        }
        check(inError(runs[0]), "\(what): its drawing in the error colour", file: file, line: line)
        check(inError(runs[1]), "\(what): its words in the error colour", file: file, line: line)
    }

    /// That nothing in `row` is red.
    private func plain(_ row: XCUIElement, _ what: String, file: StaticString = #filePath, line: UInt = #line) {
        guard row.exists else { return check(false, "\(what): not there", file: file, line: line) }
        check(!anyPixel(in: row.frame.insetBy(dx: 2, dy: 2)) { $0.red - max($0.green, $0.blue) > 90 }, "\(what): red", file: file, line: line)
    }

    /// Opens the sheet that `opener` opens, keeps a picture of it as `picture`, sees that its
    /// answer (known as `answer`) stands at its bar's end and Cancel at its start, and leaves
    /// it by Cancel.
    private func sheet(_ opener: XCUIElement, answer id: String, _ picture: String, _ what: String,
                       file: StaticString = #filePath, line: UInt = #line) {
        reach(opener, what)
        let answer = app.buttons[id]
        tap(opener, until: answer, what)
        settle()
        if id == "save-status" { statusAudienceInSight("in \(picture)") }
        shot(picture)
        inTheBar(answer, wayOut: app.buttons["cancel"], what, file: file, line: line)
        app.buttons["cancel"].tap()
        XCTAssertTrue(answer.waitForNonExistence(timeout: 10), "\(what), gone", file: file, line: line)
    }

    // MARK: - Ways

    /// Brings `element` within reach where it is not: further down the page, as the checks go
    /// down it in the order of its rows. And drawn a little further where it is not all on the
    /// screen: (partly) under the bar at the top, as `reach` may leave a row it passed on the
    /// way to another, or at the very foot of the screen (a header at 861 of 874 counted as
    /// there to be touched). What was measured of it was the bar's, or nothing.
    private func inSight(_ element: XCUIElement, _ what: String) {
        let window = app.windows.firstMatch
        // (Passed already, above the screen: the page drawn down until it shows.)
        for _ in 0..<4 where element.exists && !element.isHittable && element.frame.midY < window.frame.midY {
            drawDown()
        }
        if !(element.exists && element.isHittable) { reach(element, what) }
        let bar = app.navigationBars.allElementsBoundByIndex
            .map(\.frame).filter { $0.minY < window.frame.height / 3 }.map(\.maxY).max() ?? 0
        var drawn = false
        for _ in 0..<4 where element.exists {
            let frame = element.frame
            // (Down where it is under the bar, up where it is at the foot, by 15% of the screen.)
            let from: CGFloat, to: CGFloat
            if frame.minY < bar + 2 {
                (from, to) = (0.45, 0.6)
            } else if frame.maxY > window.frame.maxY - 34 {
                (from, to) = (0.6, 0.45)
            } else {
                break
            }
            window.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: from))
                .press(forDuration: 0.05, thenDragTo: window.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: to)))
            drawn = true
        }
        // (The page goes on moving a moment.)
        if drawn { Thread.sleep(forTimeInterval: 1) }
    }

    /// `row`, there or brought there: a list draws only the rows on the screen. Looked for a
    /// little up the page first (passed on the way to what is under it), then down it.
    private func found(_ row: XCUIElement, _ what: String) -> Bool {
        if row.waitForExistence(timeout: 5) { return true }
        for _ in 0..<3 where !row.exists { drawDown() }
        if !row.exists { reach(row, what) }
        return row.exists
    }

    /// Draws the page down under a finger, by a quarter of the screen: back up it.
    private func drawDown() {
        let window = app.windows.firstMatch
        window.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.42))
            .press(forDuration: 0.05, thenDragTo: window.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.68)))
        Thread.sleep(forTimeInterval: 0.5)
    }

    /// Parental control's code set, in its two steps, from the settings: its switch is there then.
    /// `looked`: each step kept as a picture, its answer seen at the sheet's bar's end.
    private func setParentalCode(looked: Bool = false) {
        let setup = element("parental-setup")
        reach(setup, "the way to set parental control up")
        clearOfTheFoot(setup)
        setup.tap()
        for id in ["parental-new-code", "parental-new-code-again"] {
            let field = app.secureTextFields[id]
            XCTAssertTrue(field.waitForExistence(timeout: 30), "the field \(id)")
            enterWithKeyboard("24680", in: field)
            let next = app.buttons[id == "parental-new-code" ? "parental-next" : "parental-set-code"]
            if looked {
                settle()
                shot(id == "parental-new-code" ? "settings-parental-code" : "settings-parental-code-again")
                inTheBar(next, wayOut: app.buttons[id == "parental-new-code" ? "cancel" : "parental-back"], "parental control's code, \(id)")
            }
            next.tap()
        }
        XCTAssertTrue(element("parental-code-set").waitForExistence(timeout: 30), "the code set")
        if looked {
            settle()
            shot("settings-parental-code-set")
            inTheBar(app.buttons["parental-done"], "parental control's code, set")
        }
        app.buttons["parental-done"].tap()
        XCTAssertTrue(app.switches["parental"].waitForExistence(timeout: 15), "the switch, once there is a code")
    }

    private func start(_ kind: String) {
        let plus = app.buttons["start"]
        XCTAssertTrue(plus.waitForExistence(timeout: 30), "the + over the rooms")
        let choice = app.buttons["start-\(kind)"]
        tap(plus, until: choice, "what the + starts")
        choice.tap()
    }
}
