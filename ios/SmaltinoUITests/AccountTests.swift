import ImageIO
import UIKit
import Vision
import XCTest

/// The settings' page Account, from the person over the rooms: one's own name and picture, the
/// password changed and the account deleted, its email addresses, and its devices. As
/// Android's AccountsTest, FilesTest (`changeOnesOwnNameAndPicture`) and TrustTest
/// (`devicesAreGroupedAndSeveralSignedOutAtOnce`).
final class AccountTests: AppTest {
    func testOwnNameAndPictureAreChanged() async throws {
        let lab = try Lab()
        let me = "mirte\(Lab.run)"
        // Mirte through the API as well, to see what the server has of her.
        let mirte = try await lab.register(me, "mirte-secret-1", signedIn: true)

        signIn(lab, me, "mirte-secret-1")
        openSettings("account")
        XCTAssertEqual(element("own-name-shown").label, me, "her name, before she gave one")
        shot("account")

        // A name of her own: shown here, and with the server.
        element("change-name").tap()
        let field = app.textFields["own-name"]
        XCTAssertTrue(field.waitForExistence(timeout: 30), "the field for the name")
        field.tap()
        // (Whatever the server gave her as a name goes first.)
        field.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: 40) + "Mirte Slip")
        app.buttons["own-name-save"].tap()
        try await eventually("the new name on the server") {
            try await mirte.profile()["displayname"] as? String == "Mirte Slip"
        }
        try await eventually("the new name on the screen") { element("own-name-shown").label == "Mirte Slip" }

        // A picture of her own, from the library: a large photo goes out small.
        tap(element("change-picture"), until: app.images.matching(identifier: "PXGGridLayout-Info").firstMatch, "the photo library")
        app.images.matching(identifier: "PXGGridLayout-Info").firstMatch.tap()
        try await eventually("the picture on the server", seconds: 60) {
            try await mirte.profile()["avatar_url"] as? String != nil
        }
        let address = try await mirte.profile()["avatar_url"] as! String
        let picture = try await mirte.media(address)
        let (width, height) = size(of: picture)
        XCTAssertEqual(max(width, height), 512, "at most 512 pixels a side (\(width) by \(height))")
        XCTAssertTrue(element("own-name-shown").waitForExistence(timeout: 30), "the account's page again")
        shot("profile")
    }

    /// A status of one's own (MSC4426), under one's name and picture: chosen from the
    /// suggestions, kept with the account (another device of it reads it there), and taken
    /// away again.
    func testAStatusOfOnesOwnIsSetAndCleared() async throws {
        let lab = try Lab()
        let me = "ann\(Lab.run)"
        let ann = try await lab.register(me, "ann-secret-1", signedIn: true)

        signIn(lab, me, "ann-secret-1")
        let other = try await Peer.signIn(lab, me, "ann-secret-1")
        openSettings("account")
        let status = element("own-status")
        XCTAssertTrue(status.label.contains("No status"), "none at first: \(status.label)")
        status.tap()
        let holiday = app.buttons["🌴 On holiday"]
        XCTAssertTrue(holiday.waitForExistence(timeout: 30), "the suggestions")
        statusAudienceInSight("on opening")
        shot("status")
        holiday.tap()
        XCTAssertEqual(element("status-text").value as? String, "On holiday")
        statusAudienceInSight("after choosing a suggestion")
        app.buttons["save-status"].tap()
        try await eventually("the status under her name") { status.exists && status.label.contains("🌴 On holiday") }
        try await eventually("the status with the account") {
            try await other.client.statusOf(userId: ann.userId) == Status(emoji: "🌴", text: "On holiday")
        }

        status.tap()
        let clear = app.buttons["clear-status"]
        XCTAssertTrue(clear.waitForExistence(timeout: 30), "the way to take it away")
        // (Plain: a status can be set again. Not danger.)
        notRed(clear, "clearing the status")
        clear.tap()
        try await eventually("no status under her name") { status.exists && status.label.contains("No status") }
        try await eventually("none with the account") { try await other.client.statusOf(userId: ann.userId) == nil }
    }

    /// On a short screen the last suggestion needs a scroll. Choosing it should bring
    /// the field and the words about who can see it back into view together.
    func testTheStatusAudienceReturnsAfterChoosingASuggestionInLandscape() async throws {
        try XCTSkipUnless(UIDevice.current.userInterfaceIdiom == .phone, "a phone on its side")
        let lab = try Lab()
        let me = "ann\(Lab.run)"
        try await lab.register(me, "ann-secret-1")
        signIn(lab, me, "ann-secret-1")
        openSettings("account")
        addTeardownBlock { MainActor.assumeIsolated { XCUIDevice.shared.orientation = .portrait } }
        XCUIDevice.shared.orientation = .landscapeLeft
        let window = app.windows.firstMatch
        try await eventually("the phone on its side") { window.frame.width > window.frame.height }
        let save = app.buttons["save-status"]
        tap(element("own-status"), until: save, "the status sheet")
        let keyboard = app.keyboards.firstMatch
        let field = element("status-text")
        let audience = statusAudience

        // In landscape XCTest reports the keys alone. The predictions above
        // them start 44 points higher on the lab phone. Leave a gap as well.
        func bottom(_ clearance: CGFloat = 48) -> CGFloat {
            keyboard.exists ? keyboard.frame.minY - clearance : window.frame.maxY
        }
        func visible(_ item: XCUIElement, clearance: CGFloat = 48) -> Bool {
            guard item.exists else { return false }
            let frame = item.frame
            return !frame.isEmpty && window.frame.contains(frame) && frame.minY >= save.frame.maxY && frame.maxY <= bottom(clearance)
        }
        func checkEntry(_ when: String, shot name: String) {
            XCTAssertTrue(keyboard.waitForExistence(timeout: 10))
            still(keyboard)
            still(field)
            shot(name)
            note("status entry \(when): \(field.frame) in \(window.frame), keyboard \(keyboard.frame)")
            XCTAssertGreaterThan(window.frame.width, window.frame.height)
            statusAudienceInSight(when)
            XCTAssertTrue(visible(field) && field.isHittable && field.frame.maxY <= audience.frame.minY)
            XCTAssertTrue(visible(audience), "the whole note above the predictions \(when)")
        }
        checkEntry("in landscape on opening", shot: "status-landscape")

        // Use the stretch of form we just saw, even if a drag puts the keyboard
        // away. The field must move up at least a line or leave the list.
        let holiday = app.buttons["🌴 On holiday"]
        XCTAssertFalse(visible(holiday, clearance: 24), "the last suggestion starts out of view")
        let entry = field.frame
        let start = audience.frame.midY
        let centre = window.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0))
        func scrolled() -> Bool { !field.exists || field.frame.maxY <= entry.minY }
        for _ in 0..<8 {
            if scrolled() && visible(holiday) && holiday.isHittable { break }
            let from = min(start, bottom() - 8) - window.frame.minY
            let to = max(save.frame.maxY + 8, entry.minY - 8) - window.frame.minY
            XCTAssertGreaterThan(from, to, "space to scroll the form")
            centre.withOffset(CGVector(dx: 0, dy: from))
                .press(forDuration: 0.05, thenDragTo: centre.withOffset(CGVector(dx: 0, dy: to)),
                       withVelocity: .slow, thenHoldForDuration: 0.3)
        }
        shot("status-landscape-last")
        XCTAssertTrue(scrolled(), "the form scrolled up to reach the last suggestion")
        XCTAssertFalse(save.isEnabled, "no prediction typed by the drag")
        XCTAssertTrue(visible(holiday) && holiday.isHittable, "the last suggestion in reach")
        let keptKeyboard = keyboard.exists
        note("last status suggestion \(holiday.frame) between \(save.frame.maxY) and \(bottom()), keyboard up \(keptKeyboard)")
        holiday.tap()
        try await eventually("the chosen status and its audience back in sight without scrolling") {
            visible(field) && field.isHittable && field.value as? String == "On holiday" && visible(audience)
        }
        if !keptKeyboard && !keyboard.exists { field.tap() }
        checkEntry("in landscape after choosing a suggestion", shot: "status-landscape-chosen")
        XCTAssertTrue(save.isEnabled && save.isHittable)
        app.buttons["cancel"].tap()
        XCTAssertTrue(save.waitForNonExistence(timeout: 10))
    }

    /// The account's password changed after the one it has (a wrong one refused), and the
    /// account deleted after its password, asked once more: the app goes back to signing in.
    func testThePasswordIsChangedAndTheAccountDeleted() async throws {
        let lab = try Lab()
        let me = "olav\(Lab.run)"
        try await lab.register(me, "olav-secret-1")

        signIn(lab, me, "olav-secret-1")
        openSettings("account")
        reach(element("change-password"), "the way to another password")
        element("change-password").tap()
        write("not the password", in: "password-old")
        write("olav-secret-2", in: "password-new")
        write("olav-secret-2", in: "password-again")
        shot("change-password")
        app.buttons["password-change"].tap()
        XCTAssertTrue(showing("not this account's password").waitForExistence(timeout: 30), "a wrong one refused")
        let old = app.secureTextFields["password-old"]
        old.tap()
        old.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: 20) + "olav-secret-1")
        app.buttons["password-change"].tap()
        XCTAssertTrue(app.buttons["password-change"].waitForNonExistence(timeout: 30), "the question, answered")
        XCTAssertTrue(showing("Password changed.").waitForExistence(timeout: 30), "said so")
        notNowToSavingThePassword(seconds: 3)
        // The server takes the new one, and no longer the old.
        let taken = await lab.takes(me, "olav-secret-2")
        XCTAssertTrue(taken, "the new password signs in")
        let stillTaken = await lab.takes(me, "olav-secret-1")
        XCTAssertFalse(stillTaken, "the old password no longer does")

        reach(element("delete-account"), "the way to deleting the account")
        tap(element("delete-account"), until: showing("This cannot be undone"), "the question")
        shot("delete-account")
        write("olav-secret-2", in: "delete-password")
        app.buttons["delete-confirm"].tap()
        XCTAssertTrue(app.textFields["server"].waitForExistence(timeout: 60), "the sign-in form again")
        XCTAssertFalse(app.buttons["account-close"].exists, "nothing of the settings left over it")
        let gone = await lab.takes(me, "olav-secret-2")
        XCTAssertFalse(gone, "nobody signs in to it again")
    }

    /// The password's change and the account's deletion, where the connection breaks off under
    /// the request (a lab server restarted under it, in the iOS nightly of 22 December 2026) or
    /// the server refuses it: said in plain words, never as the core says it ("error sending
    /// request for url (…/account/deactivate): … os error 54"), with the server's own words of
    /// a refusal; asked again, it goes through. The lab proxy (scripts/ios.sh starts it) cuts
    /// the request off before the server has it, or answers for the server. As Android's
    /// AccountsTest and the web's test of the same.
    func testAPasswordChangeOrDeletionCutOffOrRefusedIsSaidPlainlyAndGoesThroughAgain() async throws {
        guard let proxy = labProxy() else { throw XCTSkip("no lab proxy: run the tests through scripts/ios.sh test") }
        let lab = try Lab()
        let me = "rhoda\(Lab.run)"
        try await lab.register(me, "rhoda-secret-1")
        func rule(_ spec: [String: Any]) async throws {
            let made = try await askProxy(proxy, "POST", "/_proxy/rules", spec) as? [String: Any]
            let id = try XCTUnwrap(made?["id"] as? Int, "the proxy rule's ID: \(String(describing: made))")
            addTeardownBlock { _ = try? await askProxy(proxy, "DELETE", "/_proxy/rules/\(id)") }
        }
        // Once, where it goes with the password (after the server asked for that).
        func cutOnce(_ path: String) async throws {
            try await rule(["action": "fail", "method": "POST", "path": path, "body": "\"auth\"", "times": 1])
        }
        let unreached = "Smaltino could not reach your server. Try again."
        func nothingRaw(_ what: String) {
            for raw in ["error sending request", "os error", "/_matrix/", "M_WEAK_PASSWORD", "[400"] {
                XCTAssertFalse(showing(raw).exists, "\(what): \"\(raw)\" shown")
            }
        }

        signIn(Lab(through: proxy), me, "rhoda-secret-1")
        openSettings("account")
        try await cutOnce("/account/password$")
        reach(element("change-password"), "the way to another password")
        element("change-password").tap()
        write("rhoda-secret-1", in: "password-old")
        write("rhoda-secret-2", in: "password-new")
        write("rhoda-secret-2", in: "password-again")
        app.buttons["password-change"].tap()
        XCTAssertTrue(showing(unreached).waitForExistence(timeout: 30), "the password's change cut off, said plainly")
        nothingRaw("the password's change cut off")
        shot("change-password-unreached")
        // Refused, for a reason the app has no words of its own for: the server's with it.
        try await rule([
            "action": "answer", "method": "POST", "path": "/account/password$", "times": 1,
            "status": 400, "json": ["errcode": "M_WEAK_PASSWORD", "error": "Password is too short."],
        ])
        app.buttons["password-change"].tap()
        XCTAssertTrue(showing("Your server refused this. It said: Password is too short.").waitForExistence(timeout: 30),
                      "the refusal, said plainly")
        nothingRaw("the refusal")
        app.buttons["password-change"].tap()
        XCTAssertTrue(app.buttons["password-change"].waitForNonExistence(timeout: 30), "the question, answered")
        XCTAssertTrue(showing("Password changed.").waitForExistence(timeout: 30), "said so")
        notNowToSavingThePassword(seconds: 3)

        try await cutOnce("/account/deactivate$")
        reach(element("delete-account"), "the way to deleting the account")
        tap(element("delete-account"), until: showing("This cannot be undone"), "the question")
        write("rhoda-secret-2", in: "delete-password")
        app.buttons["delete-confirm"].tap()
        XCTAssertTrue(showing(unreached).waitForExistence(timeout: 30), "the deletion cut off, said plainly")
        nothingRaw("the deletion cut off")
        let still = await lab.takes(me, "rhoda-secret-2")
        XCTAssertTrue(still, "the account still there")
        app.buttons["delete-confirm"].tap()
        XCTAssertTrue(app.textFields["server"].waitForExistence(timeout: 60), "the sign-in form again")
        let gone = await lab.takes(me, "rhoda-secret-2")
        XCTAssertFalse(gone, "nobody signs in to it again")
    }

    /// An email address on the account, as on Android and the web: added with the code from
    /// its mail and the password (a wrong one refused), listed, and taken off again. The lab
    /// asaroton writes its mail to files, which the lab proxy reads out; the lab Synapse
    /// sends none.
    func testAnEmailAddressIsAddedWithTheCodeFromItsMailAndTakenOff() async throws {
        let lab = try Lab()
        guard try await lab.sendsMail() else { throw XCTSkip("with a lab server that sends mail, and a lab proxy to read it through") }
        let run = Lab.run
        let me = "ezra\(run)"
        let ezra = try await lab.register(me, "ezra-secret-1", signedIn: true)
        let address = "ezra\(run)@example.org"

        signIn(lab, me, "ezra-secret-1")
        openSettings("account")
        reach(element("add-email"), "the way to add an address")
        XCTAssertTrue(showing("No email address is on your account yet.").exists, "none at first")
        element("add-email").tap()
        write(address, in: "email-address")
        app.buttons["email-send"].tap()
        XCTAssertTrue(showing("A mail is on its way to \(address)").waitForExistence(timeout: 30), "the mail on its way")
        let mail = try await lab.mail(to: address)
        let code = try XCTUnwrap(mail.firstMatch(of: #/The code is: (\d+)/#)?.1, "the code in the mail: \(mail)")
        write(String(code), in: "email-code")
        write("not the password", in: "email-password")
        shot("email-code")
        app.buttons["email-add"].tap()
        XCTAssertTrue(showing("not this account's password").waitForExistence(timeout: 30), "a wrong password refused")
        let password = app.secureTextFields["email-password"]
        password.tap()
        password.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: 20) + "ezra-secret-1")
        app.buttons["email-add"].tap()
        XCTAssertTrue(app.buttons["email-add"].waitForNonExistence(timeout: 30), "the question, answered")
        notNowToSavingThePassword(seconds: 3)
        try await eventually("the address with the server") { try await ezra.emails() == [address] }
        reach(element("email-\(address)"), "the address, listed")
        // (Said under the list, which may be further down than the screen shows.)
        reach(showing("\(address) is on your account now."), "said so")
        shot("email-listed")

        // Taken off again, asked first.
        tap(element("email-remove"), until: showing("Remove this email address?"), "the question")
        app.alerts.buttons["Remove"].tap()
        XCTAssertTrue(showing("No email address is on your account yet.").waitForExistence(timeout: 30), "none left")
        try await eventually("no address with the server") { try await ezra.emails().isEmpty }
    }

    /// The account's devices in three groups: this one, those the account vouches for, and
    /// the others, each marked so; all that are not verified are chosen at once and signed
    /// out together, with the account's password.
    func testDevicesAreGroupedAndSeveralSignedOutAtOnce() async throws {
        let lab = try Lab()
        let me = "eva\(Lab.run)"
        // The account's first device, which vouches for itself.
        try await lab.register(me, "eva-secret-1")
        let first = try await Peer.signIn(lab, me, "eva-secret-1")
        try await eventually("the first device to vouch for itself", seconds: 60) { first.security?.device == .verified }

        signIn(lab, me, "eva-secret-1", device: .later)
        XCTAssertTrue(element("notice Verify").waitForExistence(timeout: 60), "word that this device is not verified")
        // Two more sign-ins, which nothing vouches for.
        let more = [try await Peer.signIn(lab, me, "eva-secret-1"), try await Peer.signIn(lab, me, "eva-secret-1")]
        openSettings("devices")
        XCTAssertTrue(element("devices current").waitForExistence(timeout: 60), "the devices")
        let firstRow = element("device \(first.client.deviceId())")
        XCTAssertTrue(firstRow.waitForExistence(timeout: 60), "the first device, listed")
        for other in more {
            XCTAssertTrue(element("device \(other.client.deviceId())").waitForExistence(timeout: 60), "a further device, listed")
        }
        // Each under its heading, and marked.
        XCTAssertEqual(element("devices verified").label, "Verified (1)")
        XCTAssertEqual(element("devices unverified").label, "Not verified (2)")
        XCTAssertTrue(firstRow.label.contains("Verified") && !firstRow.label.contains("Not verified"), "the first is vouched for: \(firstRow.label)")
        for other in more {
            let label = element("device \(other.client.deviceId())").label
            XCTAssertTrue(label.contains("Not verified") && label.contains("test peer"), "a further one is not: \(label)")
        }
        let mine = app.descendants(matching: .any).matching(NSPredicate(format: "identifier BEGINSWITH 'device ' AND label CONTAINS 'Smaltino on'")).firstMatch
        XCTAssertTrue(mine.label.contains("Not verified"), "this device is not vouched for yet: \(mine.label)")

        element("select all").tap()
        XCTAssertTrue(showing("2 devices selected").waitForExistence(timeout: 10), "both chosen")
        shot("devices")
        // The password is asked for.
        app.buttons["sign out chosen"].tap()
        let password = app.secureTextFields["sign-out password"]
        XCTAssertTrue(password.waitForExistence(timeout: 30), "the password asked for")
        password.tap()
        password.typeText("not the password")
        app.buttons["sign out confirm"].tap()
        XCTAssertTrue(showing("not this account's password").waitForExistence(timeout: 30), "the password refused")
        password.tap()
        password.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: 20) + "eva-secret-1")
        app.buttons["sign out confirm"].tap()
        // The two are gone; the one that vouches for itself, and this one, are left.
        for other in more {
            XCTAssertTrue(element("device \(other.client.deviceId())").waitForNonExistence(timeout: 60), "a further device, gone")
        }
        XCTAssertTrue(app.buttons["sign out chosen"].waitForNonExistence(timeout: 10), "nothing chosen any more")
        XCTAssertTrue(firstRow.exists, "the first is still there")
        XCTAssertTrue(showing("Smaltino on").exists, "and so is this one")
    }

    /// A new sign-in is verified from the list of devices: the request goes out from its
    /// row, and the emoji are compared on the security screen, which opens over the list.
    func testANewDeviceIsVerifiedFromTheList() async throws {
        let lab = try Lab()
        let me = "finn\(Lab.run)"
        try await lab.register(me, "finn-secret-1")

        // The app is the account's first device, and vouches for itself.
        signIn(lab, me, "finn-secret-1")
        let newcomer = try await Peer.signIn(lab, me, "finn-secret-1")
        openSettings("devices")
        XCTAssertTrue(element("devices current").waitForExistence(timeout: 60), "the devices")
        let verify = app.buttons["verify \(newcomer.client.deviceId())"]
        XCTAssertTrue(verify.waitForExistence(timeout: 90), "the way to verify the new device")
        verify.tap()

        // The new device is asked, and accepts; both show the same emoji.
        try await eventually("the request at the new device", seconds: 60) {
            if case .requested = newcomer.verification { return true }
            return false
        }
        try await newcomer.client.acceptVerification()
        XCTAssertTrue(element("verification-compare").waitForExistence(timeout: 60), "the emoji, on the security screen")
        try await eventually("the emoji at the new device") {
            if case .comparing = newcomer.verification { return true }
            return false
        }
        shot("verifying-a-device")
        element("verification-match").tap()
        try await newcomer.client.confirmVerification()
        XCTAssertTrue(element("verification-done").waitForExistence(timeout: 60), "the outcome")
        element("verification-continue").tap()
        try await eventually("the new device vouched for", seconds: 60) { newcomer.security?.device == .verified }

        // Back on the list, it stands among the verified.
        app.buttons["security-close"].tap()
        let row = element("device \(newcomer.client.deviceId())")
        try await eventually("the new device among the verified", seconds: 60) {
            row.exists && !row.label.contains("Not verified")
        }
        XCTAssertFalse(verify.exists, "nothing left to verify")
        shot("device-verified")
    }

    /// The settings open at every size of text (`openSettings`), and the names of their subjects
    /// read whole in English, Dutch and Spanish: each is a row of the list, whose words wrap at
    /// the accessibility sizes (ListRow). At the usual size and at AX2, in the device's language (`-AppleLanguages`),
    /// read from a picture of the screen with Vision's text recognition, and kept as
    /// `account-ways-<language>-<size>`. On an iPhone SE at AX2
    /// (SMALTINO_IOS_DEVICE="iPhone SE (3rd generation)") the screen's foot, "Sign out", is below
    /// the screen, and not there until the page is drawn up to it: `openSettings` knows the screen
    /// by its way out, in its bar, and signing out at the end (`signOutHere`) draws the page up
    /// to "Sign out" first.
    func testTheAccountsWaysReadWholeInEveryLanguageAndSize() async throws {
        // (Every language and size looked at, even where one before it was not as it should be.)
        continueAfterFailure = true
        let lab = try Lab()
        let name = "wanda\(Lab.run)"
        try await lab.register(name, "wanda-secret-1")
        signIn(lab, name, "wanda-secret-1")
        note("screen \(app.windows.firstMatch.frame.size)")
        let languages: [(code: String, ways: [String])] = [
            ("en", ["Devices", "Security", "Notifications", "Privacy", "Parental control",
                    "Conversations", "Appearance", "Language", "About and help"]),
            ("nl", ["Apparaten", "Beveiliging", "Meldingen", "Privacy", "Ouderlijk toezicht",
                    "Gesprekken", "Weergave", "Taal", "Over en hulp"]),
            ("es", ["Dispositivos", "Seguridad", "Notificaciones", "Privacidad", "Control parental",
                    "Conversaciones", "Apariencia", "Idioma", "Información y ayuda"]),
        ]
        let subjects = ["devices", "security", "notifications", "privacy", "parental",
                        "conversations", "appearance", "language", "about"]
        let sizes = [("usual", "UICTContentSizeCategoryL"), ("ax2", "UICTContentSizeCategoryAccessibilityL")]
        for (size, category) in sizes {
            for language in languages {
                let what = "\(language.code) at \(size)"
                app.terminate()
                app.launchArguments = ["--mute", "-UIPreferredContentSizeCategoryName", category, "-AppleLanguages", "(\(language.code))"]
                app.launch()
                XCTAssertTrue(app.buttons["account"].waitForExistence(timeout: 60), "\(what): the rooms")
                notNowToSavingThePassword(seconds: 0)
                openSettings()
                for (id, way) in zip(subjects, language.ways) {
                    let row = element("settings-\(id)")
                    reach(row, "\(what): the way \(id)")
                    XCTAssertTrue(row.label.hasPrefix(way), "\(what): \(id) says \(row.label.debugDescription), not \(way)")
                    let read = asWords(recognised(in: row.frame))
                    note("\(what): \(id) read on the screen as \(read.debugDescription)")
                    XCTAssertTrue(read.contains(way) && !read.contains("…") && !read.contains("..."),
                                  "\(what): \(way) whole on the screen, read as \(read.debugDescription)")
                }
                shot("account-ways-\(language.code)-\(size)")
                closeAccount()
            }
        }
        // At the last of them (Spanish at AX2): signed out from the screen's foot.
        openSettings()
        signOutHere()
        XCTAssertTrue(app.textFields["username"].waitForExistence(timeout: 30), "the sign-in form after signing out")
    }

    /// As released, a server typed as a plain http:// address elsewhere is refused before
    /// anything is asked of it, in plain words, and the lab server on this device is taken
    /// (decided 22 December 2026). A Debug build, as the tests run, takes plain HTTP from
    /// anywhere: `--https-only` has it take servers as a Release build does. As the web's test
    /// of the same (chat.spec.ts) and Android's SignInTest.
    func testAsReleasedAServerOnPlainHttpElsewhereIsRefusedInPlainWords() async throws {
        let lab = try Lab()
        let me = "https\(Lab.run)"
        try await lab.register(me, "https-secret-1")
        app.launchArguments.append("--https-only")
        app.launch()
        let server = app.textFields["server"]
        XCTAssertTrue(server.waitForExistence(timeout: 30), "the sign-in form")
        server.tap()
        // The lab server, as if it were elsewhere: a name that never resolves (RFC 2606).
        server.typeText("http://smaltino-lab.invalid:\(URL(string: lab.url)?.port ?? 38008)")
        app.textFields["username"].tap()
        app.textFields["username"].typeText(me)
        app.secureTextFields["password"].tap()
        app.secureTextFields["password"].typeText("https-secret-1")
        app.buttons["sign-in"].tap()
        let refusal = app.descendants(matching: .any).matching(NSPredicate(
            format: "identifier == 'sign-in-problem' AND label CONTAINS %@", "This server doesn't use a secure connection")).firstMatch
        XCTAssertTrue(refusal.waitForExistence(timeout: 30), "the refusal: \(app.debugDescription)")
        shot("plain-http-refused")
        // The same server on this device, as released still: signed in.
        signIn(lab, me, "https-secret-1")
    }
}

/// A picture's width and height in pixels.
private func size(of picture: Data) -> (Int, Int) {
    guard let source = CGImageSourceCreateWithData(picture as CFData, nil),
          let properties = CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [CFString: Any] else { return (0, 0) }
    return (properties[kCGImagePropertyPixelWidth] as? Int ?? 0, properties[kCGImagePropertyPixelHeight] as? Int ?? 0)
}

// What the tests of the settings and of the account in them share.
extension AppTest {
    /// The words that Vision's text recognition reads in `frame` (points) of the screen now,
    /// line after line. (Also for the answers of the rooms left: RoomsLookTests.)
    func recognised(in frame: CGRect) -> String {
        let screen = XCUIScreen.main.screenshot()
        guard let image = screen.image.cgImage else { return "" }
        let scale = CGFloat(image.width) / app.windows.firstMatch.frame.width
        let area = CGRect(x: frame.minX * scale, y: frame.minY * scale, width: frame.width * scale, height: frame.height * scale)
            .integral.intersection(CGRect(x: 0, y: 0, width: image.width, height: image.height))
        guard !area.isEmpty, let part = image.cropping(to: area) else { return "" }
        let request = VNRecognizeTextRequest()
        request.recognitionLevel = .accurate
        request.usesLanguageCorrection = false
        do {
            try VNImageRequestHandler(cgImage: part).perform([request])
        } catch {
            XCTFail("text recognition failed: \(error)")
            return ""
        }
        // (Vision's boxes are from 0 to 1, from the foot up.)
        return (request.results ?? []).sorted { $0.boundingBox.midY > $1.boundingBox.midY }
            .compactMap { $0.topCandidates(1).first?.string }.joined(separator: "\n")
    }

    /// What was recognised as words on one line: a name can stand on two lines between its words,
    /// the row's picture can be read as a "?" between them, and the Spanish "y" alone is now and
    /// then read as the Cyrillic letter of that shape.
    fileprivate func asWords(_ read: String) -> String {
        read.split(separator: "\n").filter { $0 != "?" }.joined(separator: " ")
            .replacingOccurrences(of: "\u{443}", with: "y")
    }

    /// Opens the settings from the person over the rooms: their list, or behind it the page of
    /// one subject, by its name in `SettingsPage` (SettingsList.swift): "notifications",
    /// "appearance". Another page of them that is open is left first, by closing them, so that the
    /// list is at its top. The list is
    /// known by its way out, which is in its bar at every size of text. (Not by its foot, "Sign
    /// out": on an iPhone SE at the accessibility sizes it is below the screen, and a list has
    /// no row there until the page is drawn up to it; `signOutHere` does that.) A page is known
    /// by `settings-page-` and its name.
    func openSettings(_ page: String? = nil) {
        let close = app.buttons["account-close"]
        let inside = app.descendants(matching: .any).matching(NSPredicate(format: "identifier BEGINSWITH 'settings-page-'")).firstMatch
        if !close.exists && inside.exists { closeAccount() }
        if !close.exists {
            let account = app.buttons["account"]
            XCTAssertTrue(account.waitForExistence(timeout: 60), "the person over the rooms")
            tap(account, until: close, "the settings")
        }
        guard let page else { return }
        let row = element("settings-\(page)")
        // (Who is signed in stands first: a list that was drawn up is drawn down again to it.)
        let window = app.windows.firstMatch
        for _ in 0..<12 where page == "account" && !(row.exists && row.isHittable) {
            window.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.42))
                .press(forDuration: 0.05, thenDragTo: window.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.68)))
        }
        reach(row, "the subject \(page)")
        tap(row, until: element("settings-page-\(page)"), "the settings' page \(page)")
        // (Its way in come to rest: a touch while it moves is lost.)
        settle()
    }

    /// Back from a page of the settings to their list. (The bar of the settings is the last one:
    /// the rooms under it have a bar too.)
    func backToTheSettings() {
        let bars = app.navigationBars
        bars.element(boundBy: bars.count - 1).buttons.firstMatch.tap()
        XCTAssertTrue(app.buttons["account-close"].waitForExistence(timeout: 10), "the settings' list again")
    }

    fileprivate var statusAudience: XCUIElement {
        showing("Everyone who shares a room with you can see your status. It is not encrypted.")
    }

    /// The field gets the keyboard on opening. Without scrolling, the whole note
    /// under it must stand clear of the keyboard's glass as well (Audit.swift).
    func statusAudienceInSight(_ when: String) {
        let keyboard = app.keyboards.firstMatch
        let audience = statusAudience
        XCTAssertTrue(keyboard.waitForExistence(timeout: 10), "the status keyboard up \(when)")
        XCTAssertTrue(audience.waitForExistence(timeout: 10), "who can see the status \(when)")
        let window = app.windows.firstMatch.frame
        let keys = keyboard.frame
        XCTAssertTrue(!keys.isEmpty && window.intersects(keys), "the status keyboard on screen \(when)")
        let frame = audience.frame
        let top = app.buttons["save-status"].frame.maxY
        // The prediction strip starts about 44 points above the reported
        // keyboard in portrait as well as landscape. Leave a gap above it.
        let bottom = keys.minY - 48
        note("status note \(when): \(frame) between \(top) and \(bottom)")
        XCTAssertTrue(!frame.isEmpty && window.contains(frame), "the whole note on screen \(when)")
        XCTAssertGreaterThanOrEqual(frame.minY, top, "the note below the bar \(when)")
        XCTAssertLessThanOrEqual(frame.maxY, bottom, "the note above the keyboard \(when)")
    }

    /// Touches "Sign out" at the foot of the settings' list, drawn up to it first; the list is open,
    /// or a page behind it. It is always asked first, and answered with signing out, also where
    /// that costs encrypted messages.
    func signOutHere() {
        if !app.buttons["account-close"].waitForExistence(timeout: 3) { backToTheSettings() }
        reach(app.buttons["sign-out"], "Sign out, at the foot of the settings' list")
        app.buttons["sign-out"].tap()
        let answer = app.descendants(matching: .any)
            .matching(NSPredicate(format: "identifier IN %@", ["sign-out-anyway", "sign-out-confirm"])).firstMatch
        XCTAssertTrue(answer.waitForExistence(timeout: 30), "asked before signing out")
        answer.tap()
    }

    /// Closes the settings, whatever page of them is open, and waits for the rooms.
    func closeAccount() {
        let close = app.buttons["account-close"]
        if !close.exists { backToTheSettings() }
        XCTAssertTrue(close.waitForExistence(timeout: 10), "the way out of the settings")
        close.tap()
        XCTAssertTrue(close.waitForNonExistence(timeout: 10), "the settings, gone")
    }

    /// Draws the page up under a finger until `element` is there to be touched.
    func reach(_ element: XCUIElement, _ what: String) {
        let window = app.windows.firstMatch
        var drawn = false
        for _ in 0..<24 {
            // iOS's "Save Password?" sheet, come while the page is drawn, takes every drag:
            // the page stood still under it to the last of them (SettingsTests, 2026-11-24).
            notNowToSavingThePassword(seconds: 0)
            // (Clear of the foot of the screen too: a switch half under it counts as there to
            // be touched, and a touch at its middle, at the very bottom, is lost.)
            if element.exists && element.isHittable && element.frame.midY < window.frame.maxY - 60 {
                if drawn { stillAgain(element) }
                return
            }
            window.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.68))
                .press(forDuration: 0.05, thenDragTo: window.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.42)))
            drawn = true
        }
        XCTAssertTrue(element.exists && element.isHittable, what)
    }

    /// Waits until `element` stands still: a page that was drawn up goes on moving a moment,
    /// and a touch while it moves only stops it (a switch touched then was not turned).
    private func stillAgain(_ element: XCUIElement) {
        var last = element.frame
        for _ in 0..<10 {
            Thread.sleep(forTimeInterval: 0.2)
            guard element.exists else { return }
            let now = element.frame
            if now == last { return }
            last = now
        }
    }

    /// The switch the tests know as `id`, found on the page.
    func toggle(_ id: String) -> XCUIElement {
        let toggle = app.switches[id]
        reach(toggle, "the switch \(id)")
        return toggle
    }

    /// Whether a switch is on.
    func isOn(_ toggle: XCUIElement) -> Bool { toggle.value as? String == "1" }

    /// Turns the switch the tests know as `id` over, and waits until it shows so. (A touch on
    /// the middle of its row does nothing: the switch itself is at the row's end.)
    func flip(_ id: String) {
        let toggle = toggle(id)
        let before = toggle.value as? String ?? ""
        let turned = NSPredicate(format: "value != %@", before)
        // Touched once more if nothing came of it in a while: on a Mac that several runs share,
        // a touch was seen to come to nothing (2026-11-22), the switch in plain sight.
        for wait in [8.0, 15.0] {
            notNowToSavingThePassword(seconds: 0)
            toggle.coordinate(withNormalizedOffset: CGVector(dx: 0.92, dy: 0.5)).tap()
            if XCTWaiter().wait(for: [XCTNSPredicateExpectation(predicate: turned, object: toggle)], timeout: wait) == .completed { return }
        }
        XCTFail("the switch \(id), turned")
    }

    /// The colour of the screen at a point (in points), as red, green and blue up to 255.
    func colour(at point: CGPoint) -> (red: Int, green: Int, blue: Int) {
        colour(at: point, in: XCUIScreen.main.screenshot().image)
    }

    /// The same, in a picture of the screen that was taken already: for looking at several
    /// points of one moment.
    func colour(at point: CGPoint, in screenshot: UIImage) -> (red: Int, green: Int, blue: Int) {
        guard let image = screenshot.cgImage else { return (-1, -1, -1) }
        let scale = CGFloat(image.width) / screenshot.size.width
        var pixel = [UInt8](repeating: 0, count: 4)
        guard let context = CGContext(data: &pixel, width: 1, height: 1, bitsPerComponent: 8, bytesPerRow: 4,
                                      space: CGColorSpace(name: CGColorSpace.sRGB)!,
                                      bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else { return (-1, -1, -1) }
        let (x, y) = (Int(point.x * scale), Int(point.y * scale))
        context.draw(image, in: CGRect(x: -x, y: -(image.height - 1 - y), width: image.width, height: image.height))
        return (Int(pixel[0]), Int(pixel[1]), Int(pixel[2]))
    }
}

extension Lab {
    /// Whether the server signs `name` in with `password`.
    func takes(_ name: String, _ password: String) async -> Bool {
        let answer = try? await call("POST", "/_matrix/client/v3/login", [
            "type": "m.login.password", "identifier": ["type": "m.id.user", "user": name], "password": password,
        ])
        return answer?["access_token"] != nil
    }

    /// The lab proxy (scripts/lab-proxy.py), which scripts/ios.sh starts for a run: it reads
    /// out the mail the lab server sent, which a test on the Mac cannot get at.
    private var proxy: String? {
        ProcessInfo.processInfo.environment["SMALTINO_PROXY"].flatMap { $0.isEmpty ? nil : $0 }
    }

    /// What the lab proxy answers about the newest mail to `address`: its status, and the mail.
    private func askForMail(to address: String) async throws -> (Int, String) {
        guard let proxy, var asked = URLComponents(string: "\(proxy)/_proxy/mail") else { return (0, "") }
        asked.queryItems = [URLQueryItem(name: "to", value: address)]
        let (data, response) = try await URLSession.shared.data(from: asked.url!)
        return ((response as? HTTPURLResponse)?.statusCode ?? 0, String(decoding: data, as: UTF8.self))
    }

    /// Whether the lab server sends mail that a test can read (the lab Synapse sends none).
    func sendsMail() async throws -> Bool {
        guard proxy != nil else { return false }
        return try await askForMail(to: "nobody@example.org").0 != 501
    }

    /// The newest mail the lab server sent to `address`, once it is there.
    func mail(to address: String) async throws -> String {
        let until = Date().addingTimeInterval(20)
        while Date() < until {
            let (status, mail) = try await askForMail(to: address)
            if status == 200 { return mail }
            try await Task.sleep(for: .milliseconds(300))
        }
        throw LabError(what: "no mail to \(address)")
    }
}

extension Someone {
    /// Their name and picture, as the server has them.
    func profile() async throws -> [String: Any] {
        try await lab.call("GET", "/_matrix/client/v3/profile/\(quoted(userId))", token: token)
    }

    /// The email addresses on their account.
    func emails() async throws -> [String] {
        let answer = try await lab.call("GET", "/_matrix/client/v3/account/3pid", token: token)
        return (answer["threepids"] as? [[String: Any]] ?? []).filter { $0["medium"] as? String == "email" }
            .compactMap { $0["address"] as? String }
    }

    /// A part of an address, written so that it is one.
    func quoted(_ part: String) -> String {
        part.addingPercentEncoding(withAllowedCharacters: .alphanumerics.union(CharacterSet(charactersIn: "-._~")))!
    }
}
