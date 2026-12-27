import XCTest

/// Links into Matrix that the app is opened at from outside, by a page or another app
/// (OutsideLinks.swift): `matrix:` addresses, as the spec has them. A room she is in opens, at
/// the message the link names; a room she is not in is joined after asking, with what it is;
/// a person is shown, with the way to write to them; a link that leads nowhere says so. One
/// opened before she signed in is followed once she has. As on Android (OutsideLinkTest.kt)
/// and the web ("a link from outside opens its room, message or person, also through the sign-in").
///
/// The project's own `https://links.smaltino.org/#/…` reaches the app only in the build that
/// has that host's association (scripts/ios-sign-in-entitlements.py), which a simulator's has
/// not: iOS hands it to Safari here (PhoneLinkTests opens it through iOS on a real iPhone). Its
/// reading is the core's, as matrix.to's (links.rs); here it is followed as a link in a message.
final class OutsideLinkTests: RoomTest {
    func testMatrixLinksFromOutsideOpenRoomsMessagesAndPeople() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = try await lab.register("ola\(run)", "ola-secret-1", signedIn: true)
        let max = try await lab.register("max\(run)", "max-secret-1", signedIn: true)
        let maxName = "Max Kiln \(run)"
        _ = try await lab.call("PUT", "/_matrix/client/v3/profile/\(escaped(max.userId))/displayname",
                               ["displayname": maxName], token: max.token)
        let server = max.server
        let (wheel, glaze) = ("Wheel \(run)", "Glaze \(run)")
        // A room she is in, with a message a good way back; and one she is not in.
        let wheelId = try await max.createPublicRoom(named: wheel, alias: "wheel-o-\(run)")
        try await me.join(wheelId)
        let word = try await max.send("a word to come back to", to: wheelId)
        for n in 1...40 { try await max.send("turn \(n) of the wheel", to: wheelId) }
        let glazeId = try await max.createPublicRoom(named: glaze, alias: "glaze-o-\(run)")
        try await max.send("welcome to the glaze room", to: glazeId)

        signIn(lab, "ola\(run)", "ola-secret-1")
        XCTAssertTrue(app.buttons["room \(wheel)"].waitForExistence(timeout: 60), "her room, in the list")
        let title = app.buttons["room-title"]

        // To a room she is in, by its address: opened, nothing asked.
        open("matrix:r/wheel-o-\(run):\(server)")
        try await eventually("the room the link names, open", seconds: 60) { title.exists && title.label.contains(wheel) }
        XCTAssertTrue(message("turn 40 of the wheel").waitForExistence(timeout: 30), "at its latest")
        XCTAssertFalse(app.buttons["link-join"].exists, "nothing asked: she is in it")
        shot("outside-link-room")

        // To a message in it, by the room's ID and the message's, as the spec writes them:
        // the room opened anew, at the message, which is marked.
        open("matrix:roomid/\(escaped(String(wheelId.dropFirst())))/e/\(escaped(String(word.dropFirst())))?via=\(server)")
        let said = message("a word to come back to")
        try await eventually("the message the link names, in sight", seconds: 60) { said.exists && said.isHittable }
        try await eventually("and marked") { said.label.contains("Linked message") }
        XCTAssertTrue(title.label.contains(wheel), title.label)
        shot("outside-link-message")

        // To a room she is not in: asked first, with what the room is; joined, it opens.
        let join = app.buttons["link-join"]
        open("matrix:r/glaze-o-\(run):\(server)?action=join")
        XCTAssertTrue(join.waitForExistence(timeout: 60), "the question before joining")
        XCTAssertTrue(showing("Join this room?").exists, "the question")
        let preview = element("room-preview")
        XCTAssertTrue(preview.waitForExistence(timeout: 30), "what the room is")
        XCTAssertTrue(preview.label.contains(glaze), "the room by its name: \(preview.label)")
        shot("outside-link-join")
        let joinedBefore = try await max.joined(in: glazeId)
        XCTAssertFalse(joinedBefore.contains(me.userId), "not in the room before she says so")
        join.tap()
        XCTAssertTrue(message("welcome to the glaze room").waitForExistence(timeout: 60), "the room, joined and opened")
        XCTAssertTrue(title.label.contains(glaze), title.label)
        try await eventually("in the room, at the server") { try await max.joined(in: glazeId).contains(me.userId) }

        // The project's own link, in a message: followed in the app as matrix.to's is.
        let ours = "https://links.smaltino.org/#/%23wheel-o-\(run):\(server)"
        try await max.send(ours, to: glazeId)
        let link = message(ours)
        XCTAssertTrue(link.waitForExistence(timeout: 60), "the link, in the conversation")
        follow(link, "the room the project's link names") { title.label.contains(wheel) }
        XCTAssertFalse(join.exists, "nothing asked: she is in it")

        // To a person: who they are, and the way to write to them, which opens the
        // conversation with them.
        open("matrix:u/\(escaped(String(max.userId.dropFirst())))?action=chat")
        let person = element("linked-person")
        XCTAssertTrue(person.waitForExistence(timeout: 60), "the person the link names")
        try await eventually("their name, as their server has it") { self.element("linked-person-name").label == maxName }
        XCTAssertEqual(element("linked-person-id").label, max.userId, "and their address")
        XCTAssertFalse(element("linked-person-nobody").exists, "someone their server knows")
        XCTAssertTrue(element("person-share").waitForExistence(timeout: 10))
        XCTAssertEqual(element("person-copy-link").label, "Copy link")
        shot("outside-link-person")
        let write = app.buttons["linked-person-message"]
        try await eventually("the way to write to them") { write.exists && write.isEnabled }
        write.tap()
        XCTAssertTrue(person.waitForNonExistence(timeout: 30), "the sheet, gone")
        try await eventually("the conversation with them, open", seconds: 60) {
            title.exists && !title.label.contains(glaze) && !title.label.contains(wheel)
        }
        XCTAssertTrue(element("composer").waitForExistence(timeout: 30), "with its box")
        try await eventually("they are asked in, at the server", seconds: 60) { !(try await max.invitations().isEmpty) }

        // Someone nobody has: said so, and nothing to write to.
        open("matrix:u/nobody-\(run):\(server)")
        XCTAssertTrue(element("linked-person-nobody").waitForExistence(timeout: 60), "nobody by that address")
        XCTAssertFalse(app.buttons["linked-person-message"].exists, "no way to write to nobody")
        XCTAssertFalse(element("person-share").exists)
        XCTAssertFalse(element("person-copy-link").exists)
        shot("outside-link-nobody")
        app.buttons["linked-person-close"].tap()
        XCTAssertTrue(person.waitForNonExistence(timeout: 30), "closed")

        // A matrix: address that leads nowhere: said until closed, and nothing else changes.
        let nowhere = app.alerts["Matrix links"]
        open("matrix:x/nothing-\(run)", until: nowhere)
        XCTAssertTrue(nowhere.waitForExistence(timeout: 30), "said to lead nowhere")
        XCTAssertTrue(nowhere.staticTexts["This link does not lead to a room, a message or a person."].exists, "in those words")
        shot("outside-link-nowhere")
        nowhere.buttons["Close"].tap()
        XCTAssertTrue(nowhere.waitForNonExistence(timeout: 30), "closed")
        XCTAssertTrue(element("composer").exists, "the conversation, still open")
    }

    /// A link opened before she signed in waits for her, and is followed once she has, at the
    /// message it names.
    func testALinkOpenedBeforeSigningInIsFollowedAfterwards() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = try await lab.register("ida\(run)", "ida-secret-1", signedIn: true)
        let max = try await lab.register("max\(run)", "max-secret-1", signedIn: true)
        let kiln = "Kiln \(run)"
        let kilnId = try await max.createRoom(named: kiln, invite: [me.userId])
        try await me.join(kilnId)
        let word = try await max.send("the kiln is warm", to: kilnId)
        for n in 1...30 { try await max.send("shelf \(n) is loaded", to: kilnId) }

        app.launch()
        let field = app.textFields["server"]
        XCTAssertTrue(field.waitForExistence(timeout: 30), "the sign-in form")
        open("matrix:roomid/\(escaped(String(kilnId.dropFirst())))/e/\(escaped(String(word.dropFirst())))?via=\(max.server)")
        XCTAssertTrue(field.waitForExistence(timeout: 30), "still the sign-in form")
        // Signed in on the form as it stands: the app is not started anew (`signIn` would).
        field.tap()
        field.typeText(lab.url)
        app.textFields["username"].tap()
        app.textFields["username"].typeText("ida\(run)")
        app.secureTextFields["password"].tap()
        app.secureTextFields["password"].typeText("ida-secret-1")
        app.buttons["sign-in"].tap()
        notNowToSavingThePassword()
        let title = app.buttons["room-title"]
        try await eventually("the room the link names, open", seconds: 90) { title.exists && title.label.contains(kiln) }
        let said = message("the kiln is warm")
        try await eventually("the message the link names, in sight", seconds: 60) { said.exists && said.isHittable }
        try await eventually("and marked") { said.label.contains("Linked message") }
        XCTAssertFalse(app.buttons["link-join"].exists, "nothing asked: she is in it")
        shot("outside-link-after-sign-in")
    }

    /// Touches the link that `said` is (a message that is a link and nothing else), until it
    /// `led` where it leads. (As MessageActionTests does.)
    private func follow(_ said: XCUIElement, _ what: String, patience: TimeInterval = 10, until led: () -> Bool) {
        for height in [0.5, 0.3, 0.7] {
            notNowToSavingThePassword(seconds: 0)
            guard said.exists, said.isHittable else { break }
            said.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: height)).tap()
            let until = Date().addingTimeInterval(patience)
            while Date() < until {
                if led() { return }
                Thread.sleep(forTimeInterval: 0.3)
            }
        }
        let until = Date().addingTimeInterval(patience)
        while Date() < until && !led() { Thread.sleep(forTimeInterval: 0.3) }
        XCTAssertTrue(led(), what)
    }

    /// Opens `link` as a page or another app does: through iOS, which may ask first whether
    /// to open the app (`app.open` would start it anew). With `until`, returns as soon as that
    /// is there.
    private func open(_ link: String, until shown: XCUIElement? = nil) {
        XCUIDevice.shared.system.open(URL(string: link)!)
        let openIt = XCUIApplication(bundleIdentifier: "com.apple.springboard").buttons["Open"]
        let until = Date().addingTimeInterval(shown == nil ? 3 : 20)
        while Date() < until {
            if let shown, shown.exists { return }
            if openIt.exists {
                openIt.tap()
                if shown == nil { break }
            }
            Thread.sleep(forTimeInterval: 0.2)
        }
        XCTAssertTrue(app.wait(for: .runningForeground, timeout: 15), "the app, in front")
    }

    private func escaped(_ part: String) -> String {
        part.addingPercentEncoding(withAllowedCharacters: .alphanumerics.union(CharacterSet(charactersIn: "-._~:")))!
    }
}
