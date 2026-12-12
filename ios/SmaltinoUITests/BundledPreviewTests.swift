import XCTest

/// A link's preview goes along with its message (MSC4095): the sender's app asks its own
/// homeserver once, shows the card above the box, where it can be taken away, and sends it in
/// the message; a reader's app shows one sent along without asking any server, with the host
/// the link really leads to, and none for a link the message does not hold. In an encrypted
/// room the card is offered, and the server asked only once the user says so. The lab's servers
/// fetch no pages: the app reaches its server through the lab proxy, which answers for this
/// test's pages and tells what it was asked. As the web's and Android's tests of the same.
final class BundledPreviewTests: FurnitureTest {
    func testALinksPreviewGoesAlongWithItsMessage() async throws {
        let lab = try Lab()
        guard let proxy = labProxy() else { throw XCTSkip("no lab proxy: run the tests through scripts/ios.sh test") }
        let run = Lab.run
        // This test's pages alone: classes run side by side through one proxy.
        let pages = "/media/preview_url.*glass\\.example\\.org(/|%2[Ff])(one|two|seal)\(run)(&|$)"
        let rule = try await askProxy(proxy, "POST", "/_proxy/rules", [
            "action": "answer", "path": pages,
            "json": ["og:title": "Smaltino, sent along", "og:description": "Potash glass coloured with cobalt oxide.",
                     "og:site_name": "Glass Notes"],
        ]) as? [String: Any]
        /// How often a server was asked for a preview of the pages that `pattern` finds.
        func asked(_ pattern: String) async throws -> Int {
            (try await askProxy(proxy, "POST", "/_proxy/log", ["path": pattern]) as? [Any])?.count ?? -1
        }
        func asked(page: String) async throws -> Int {
            try await asked("/media/preview_url.*glass\\.example\\.org(/|%2[Ff])\(page)\(run)(&|$)")
        }
        let me = "ivo\(run)"
        try await lab.register(me, "ivo-secret-1")
        let sem = try await lab.register("vera\(run)", "vera-secret-1", signedIn: true)
        let myId = "@\(me):\(sem.server)"
        let open = "Sent along \(run)"
        let openId = try await sem.createRoom(named: open, invite: [myId])
        try await sem.send("the kiln is open", to: openId)

        signIn(Lab(through: proxy), me, "ivo-secret-1")
        accept(open, saying: "the kiln is open")
        let composer = element("composer")
        XCTAssertTrue(composer.waitForExistence(timeout: 30), "the box to write in")
        notNowToSavingThePassword(seconds: 0)

        // A room the server can read: the card comes above the box by itself, and can be
        // taken away; the message then says that none is wanted.
        let card = element("outgoing-preview")
        let first = "https://glass.example.org/one\(run)"
        composer.tap()
        composer.typeText("see \(first) now")
        XCTAssertTrue(card.waitForExistence(timeout: 30), "the card of the link above the box")
        XCTAssertTrue(card.label.contains("Smaltino, sent along"), "the page's title: \(card.label)")
        shot("box-preview")
        element("remove-preview").tap()
        XCTAssertTrue(card.waitForNonExistence(timeout: 10), "the card taken away")
        app.buttons["send"].tap()
        XCTAssertTrue(message("see \(first) now").waitForExistence(timeout: 30), "the message sent")
        let bare = try await sentContent(by: sem, in: openId, saying: "see \(first) now")
        XCTAssertEqual((bare["m.url_previews"] as? [Any])?.count, 0, "none wanted: \(bare)")
        XCTAssertEqual((bare["com.beeper.linkpreviews"] as? [Any])?.count, 0, "under Beeper's name too: \(bare)")

        // With the card, the preview goes along, under both names.
        let second = "https://glass.example.org/two\(run)"
        composer.tap()
        composer.typeText("and \(second)")
        XCTAssertTrue(card.waitForExistence(timeout: 30), "the card of the second link")
        app.buttons["send"].tap()
        XCTAssertTrue(message("and \(second)").waitForExistence(timeout: 30), "the second message sent")
        let along = try await sentContent(by: sem, in: openId, saying: "and \(second)")
        let stable = (along["m.url_previews"] as? [[String: Any]])?.first
        XCTAssertEqual(stable?["matrix:matched_url"] as? String, second, "the link it is of: \(along)")
        XCTAssertEqual(stable?["og:title"] as? String, "Smaltino, sent along", "what the page says: \(along)")
        let beeper = (along["com.beeper.linkpreviews"] as? [[String: Any]])?.first
        XCTAssertEqual(beeper?["matched_url"] as? String, second, "under Beeper's name: \(along)")
        // Its own card is the one sent along.
        XCTAssertTrue(element("link-card").waitForExistence(timeout: 30), "the card under the message")
        let fetched = try await asked(pages)
        XCTAssertEqual(fetched, 2, "the server asked once for each link, by the box")

        // A preview another app sent along: shown as it came, naming where the link leads
        // beside what the preview calls the site, and no server is asked.
        let ware = "https://ware\(run).example.org/glaze"
        try await sem.sendEvent("m.room.message", [
            "msgtype": "m.text", "body": "the glaze is on \(ware)",
            "m.url_previews": [["matrix:matched_url": ware, "og:title": "Your bank", "og:site_name": "bank.example.org"]],
        ], to: openId)
        XCTAssertTrue(message("the glaze is on").waitForExistence(timeout: 30), "the message with a preview sent along")
        let given = app.descendants(matching: .any)
            .matching(NSPredicate(format: "identifier == 'link-card' AND label CONTAINS 'Your bank'")).firstMatch
        XCTAssertTrue(given.waitForExistence(timeout: 30), "the preview sent along")
        XCTAssertTrue(given.label.contains("ware\(run).example.org"), "where the link really leads: \(given.label)")
        shot("preview-sent-along")
        // One of a link the message does not hold: none.
        try await sem.sendEvent("m.room.message", [
            "msgtype": "m.text", "body": "nothing but https://ware\(run).example.org/real",
            "m.url_previews": [["matrix:matched_url": "https://bank.example.org", "og:title": "False bank"]],
        ], to: openId)
        XCTAssertTrue(message("nothing but").waitForExistence(timeout: 30), "the message with a false preview")
        try await Task.sleep(for: .seconds(3))
        XCTAssertFalse(showing("False bank").exists, "no preview of a link the message does not hold")
        let wares = try await asked("/media/preview_url.*ware\(run)\\.example\\.org")
        XCTAssertEqual(wares, 0, "no server asked about either")

        // An encrypted room: the card is offered, and the server asked only when the user says so.
        back()
        let locked = "Sealed along \(run)"
        _ = try await sem.createSealedRoom(named: locked, invite: [myId])
        expandSection("Invites")
        let accept = app.buttons["accept \(locked)"]
        XCTAssertTrue(accept.waitForExistence(timeout: 60), "the invitation to \(locked)")
        tap(accept, until: composer, "the conversation of \(locked)")
        composer.tap()
        composer.typeText("sealed https://glass.example.org/seal\(run)")
        let offer = element("add-preview")
        XCTAssertTrue(offer.waitForExistence(timeout: 30), "a preview offered")
        shot("box-preview-offered")
        try await Task.sleep(for: .seconds(3))
        let unasked = try await asked(page: "seal")
        XCTAssertEqual(unasked, 0, "a link from an encrypted room not shown to the server unasked")
        XCTAssertFalse(card.exists, "no card unasked")
        offer.tap()
        XCTAssertTrue(card.waitForExistence(timeout: 30), "the card, once asked for")
        let once = try await asked(page: "seal")
        XCTAssertEqual(once, 1, "asked once, when the user said so")
        app.buttons["send"].tap()
        XCTAssertTrue(message("sealed https://glass.example.org/seal\(run)").waitForExistence(timeout: 30), "the sealed message sent")
        XCTAssertTrue(element("link-card").waitForExistence(timeout: 30), "its card, sent along")
        if let id = rule?["id"] { _ = try await askProxy(proxy, "DELETE", "/_proxy/rules/\(id)") }
    }

    /// The content of the latest message in `roomId` whose plain text is `body`, as `who`
    /// reads it through the API, once it is there.
    private func sentContent(by who: Someone, in roomId: String, saying body: String) async throws -> [String: Any] {
        for _ in 0..<60 {
            let found = try await who.events(in: roomId)
                .compactMap { $0["content"] as? [String: Any] }
                .first { $0["body"] as? String == body }
            if let found { return found }
            try await Task.sleep(for: .milliseconds(500))
        }
        XCTFail("\(body) never reached the server")
        return [:]
    }
}
