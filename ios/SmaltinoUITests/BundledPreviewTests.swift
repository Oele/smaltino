import UIKit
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
        // Whatever the server says of previews: the lab Synapse says it makes none.
        try await previewsSaid(proxy, for: me, nil)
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
        // A finger held on the card is held on the message: what can be done with it, and the
        // page is not opened. (The card was a button, which kept that to itself: 2026-12-25.)
        given.press(forDuration: 1)
        let actions = element("action-reply")
        XCTAssertTrue(actions.waitForExistence(timeout: 10), "what can be done with the message, after a finger held on its card")
        shot("link-card-held")
        XCTAssertEqual(app.state, .runningForeground, "the page not opened by it")
        for _ in 0..<3 where actions.exists {
            app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.08)).tap()
            _ = actions.waitForNonExistence(timeout: 5)
        }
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

    /// A link in something its writer hid (a spoiler) is hidden as its words are: what can be
    /// done with the message does not name it, there is no card of its page, also none that was
    /// sent along, and the server is not asked about it. All of that once the reader opens what
    /// hides it. A link in sight beside it is offered and has its card. As on the web and
    /// Android.
    func testALinkThatAMessageHidesHasNoCardUntilItIsOpened() async throws {
        continueAfterFailure = true
        let lab = try Lab()
        guard let proxy = labProxy() else { throw XCTSkip("no lab proxy: run the tests through scripts/ios.sh test") }
        let run = Lab.run
        func pages(_ name: String) -> String { "/media/preview_url.*glass\\.example\\.org(/|%2[Ff])cov\(run)(/|%2[Ff])\(name)(&|$)" }
        func at(_ name: String) -> String { "https://glass.example.org/cov\(run)/\(name)" }
        var rules: [Any] = []
        for name in ["alone", "seen", "beside", "along"] {
            rules.append(try await askProxy(proxy, "POST", "/_proxy/rules", ["action": "answer", "path": pages(name), "json": ["og:title": "Page of \(name)"]]))
        }
        func asked(_ name: String) async throws -> Int {
            (try await askProxy(proxy, "POST", "/_proxy/log", ["path": pages(name)]) as? [Any])?.count ?? -1
        }
        let me = "eva\(run)"
        let eva = try await lab.register(me, "eva-secret-1", signedIn: true)
        let finn = try await lab.register("finn\(run)", "finn-secret-1", signedIn: true)
        let room = "Covers \(run)"
        let roomId = try await finn.createRoom(named: room, invite: [eva.userId])
        func say(_ body: String, _ html: String, _ more: [String: Any] = [:]) async throws {
            let content: [String: Any] = ["msgtype": "m.text", "body": body, "format": "org.matrix.custom.html", "formatted_body": html]
            try await finn.sendEvent("m.room.message", content.merging(more) { $1 }, to: roomId)
        }
        try await eva.join(roomId)
        try await say("alone: \(at("alone"))", "alone: <span data-mx-spoiler=\"why\">\(at("alone"))</span>")
        try await say("both: \(at("beside")) and \(at("seen"))",
                      "both: <span data-mx-spoiler><a href=\"\(at("beside"))\">this</a></span> and <a href=\"\(at("seen"))\">that</a>")
        try await say("along: \(at("along"))", "along: <span data-mx-spoiler><a href=\"\(at("along"))\">there</a></span>",
                      ["m.url_previews": [["matrix:matched_url": at("along"), "og:title": "Came along"]]])

        app.launchArguments += ["--tell-actions", "Show hidden text"]
        signIn(Lab(through: proxy), me, "eva-secret-1")
        // Whatever the server says of previews: the lab Synapse says it makes none.
        try await previewsSaid(proxy, for: me, nil)
        touch(app.buttons["room \(room)"], until: message("along: "), "the conversation")
        func card(_ title: String) -> XCUIElement {
            app.descendants(matching: .any).matching(NSPredicate(format: "identifier == 'link-card' AND label CONTAINS %@", title)).firstMatch
        }
        /// How many links the list of what can be done with a message offers.
        func offered(_ words: String) -> Int {
            // (Held on its words, near their start: its middle may be a card, a button of its own.)
            let said = app.staticTexts.matching(NSPredicate(format: "label BEGINSWITH %@", words)).firstMatch
            XCTAssertTrue(said.waitForExistence(timeout: 30), "the words of \(words)")
            for _ in 0..<3 where !element("action-copy").exists {
                said.coordinate(withNormalizedOffset: .zero).withOffset(CGVector(dx: 12, dy: 10)).press(forDuration: 1)
                if element("action-copy").waitForExistence(timeout: 8) { break }
            }
            XCTAssertTrue(element("action-copy").exists, "what can be done with \(words)")
            let found = app.buttons.matching(identifier: "action-copy-link").count
            element("action-copy").tap()
            XCTAssertTrue(element("action-copy").waitForNonExistence(timeout: 10), "the list gone")
            return found
        }

        XCTAssertTrue(card("Page of seen").waitForExistence(timeout: 30), "the card of the link in sight")
        try await Task.sleep(for: .seconds(3))
        shot("hidden-links-covered")
        for title in ["Page of alone", "Page of beside", "Page of along", "Came along"] {
            XCTAssertFalse(card(title).exists, "a card of a hidden link: \(title)")
        }
        for name in ["alone", "beside", "along"] {
            let times = try await asked(name)
            XCTAssertEqual(times, 0, "the server asked about \(name)")
        }
        XCTAssertTrue(message("alone: ").label.contains("alone: (why) hidden text"), "why it is hidden: \(message("alone: ").label)")
        XCTAssertEqual(offered("alone: "), 0, "links offered of the one alone")
        XCTAssertEqual(offered("both: "), 1, "links offered of the two")
        XCTAssertEqual(offered("along: "), 0, "links offered of the one with a card sent along")

        // Each opened, by VoiceOver's action, from the first on.
        for (words, title, links) in [("alone: ", "Page of alone", 1), ("both: ", "Page of beside", 2), ("along: ", "Came along", 1)] {
            element("actions-told").tap()
            XCTAssertTrue(card(title).waitForExistence(timeout: 30), "the card of \(words)once it is opened")
            XCTAssertEqual(offered(words), links, "links offered of \(words)once it is opened")
        }
        shot("hidden-links-opened")
        let times = try await asked("along")
        XCTAssertEqual(times, 0, "the server asked about the one with a card")
        for case let rule as [String: Any] in rules {
            if let id = rule["id"] { _ = try await askProxy(proxy, "DELETE", "/_proxy/rules/\(id)") }
        }
    }

    /// An edit keeps the preview its message had where it keeps the link, without asking the
    /// server again, and gets the new link's own where it changes it; given up, an edit leaves
    /// the box its card, also where the words it had were the very same. A preview that could
    /// not be had says so, and is had when tried again; a message that could not be sent shows
    /// its own card; the picture of someone else's preview waits where the account hides
    /// pictures. As the web's test of the same.
    func testAnEditKeepsOrRenewsItsPreview() async throws {
        let lab = try Lab()
        guard let proxy = labProxy() else { throw XCTSkip("no lab proxy: run the tests through scripts/ios.sh test") }
        let run = Lab.run
        func page(_ name: String) -> String { "/media/preview_url.*glass\\.example\\.org(/|%2[Ff])\(name)\(run)(&|$)" }
        var rules: [Any] = []
        // The mended page: the server's answer is an error, to each of the three tries of the
        // first asking (the core tries a preview three times), which the app keeps as "none";
        // then the preview. Trying again gets past the kept answer.
        rules.append(try await askProxy(proxy, "POST", "/_proxy/rules", [
            "action": "answer", "path": page("mend"), "status": 500,
            "json": ["errcode": "M_UNKNOWN", "error": "lab proxy"], "times": 3,
        ]))
        for (name, title) in [("first", "The first page"), ("second", "The second page"), ("mend", "The mended page")] {
            rules.append(try await askProxy(proxy, "POST", "/_proxy/rules", [
                "action": "answer", "path": page(name), "json": ["og:title": title],
            ]))
        }
        func asked(_ name: String) async throws -> Int {
            (try await askProxy(proxy, "POST", "/_proxy/log", ["path": page(name)]) as? [Any])?.count ?? -1
        }
        let me = "una\(run)"
        let una = try await lab.register(me, "una-secret-1", signedIn: true)
        // The account hides pictures (MSC4278): the picture of someone else's preview waits.
        for type in ["m.media_preview_config", "io.element.msc4278.media_preview_config"] {
            try await una.setAccountData(type, ["media_previews": "off", "invite_avatars": "on"])
        }
        let wim = try await lab.register("wim\(run)", "wim-secret-1", signedIn: true)
        let room = "Edits along \(run)"
        let roomId = try await wim.createRoom(named: room, invite: [una.userId])
        let png = UIGraphicsImageRenderer(size: CGSize(width: 8, height: 8)).pngData { context in
            UIColor.systemTeal.setFill()
            context.fill(CGRect(x: 0, y: 0, width: 8, height: 8))
        }
        let picture = try await wim.uploadMedia(png, mime: "image/png", named: "glaze.png")
        let ware = "https://ware\(run).example.org/glaze"
        try await wim.sendEvent("m.room.message", [
            "msgtype": "m.text", "body": "the glaze is on \(ware)",
            "m.url_previews": [["matrix:matched_url": ware, "og:title": "The glaze", "og:image": picture]],
        ], to: roomId)

        signIn(Lab(through: proxy), me, "una-secret-1")
        // Whatever the server says of previews: the lab Synapse says it makes none.
        try await previewsSaid(proxy, for: me, nil)
        accept(room, saying: "the glaze is on")
        let composer = element("composer")
        XCTAssertTrue(composer.waitForExistence(timeout: 30), "the box to write in")
        notNowToSavingThePassword(seconds: 0)
        let waiting = element("link-picture-hidden")
        XCTAssertTrue(waiting.waitForExistence(timeout: 30), "the picture of Wim's preview, waiting")
        XCTAssertEqual(waiting.label, "Show the picture")
        shot("preview-picture-waiting")
        waiting.tap()
        XCTAssertTrue(waiting.waitForNonExistence(timeout: 30), "the picture, asked for")

        let card = element("outgoing-preview")
        func boxCard(_ title: String) -> XCUIElement {
            app.descendants(matching: .any)
                .matching(NSPredicate(format: "identifier == 'outgoing-preview' AND label CONTAINS %@", title)).firstMatch
        }
        let first = "https://glass.example.org/first\(run)"
        composer.tap()
        composer.typeText("the first: \(first)")
        XCTAssertTrue(boxCard("The first page").waitForExistence(timeout: 30), "the card of the first link")
        app.buttons["send"].tap()
        XCTAssertTrue(message("the first: \(first)").waitForExistence(timeout: 30), "the message sent")
        XCTAssertTrue(card.waitForNonExistence(timeout: 10), "the box without a card")

        // Corrected with its link kept: the box has the message's card, and the correction too.
        press(message("the first: \(first)"), until: element("action-edit"), "a correction offered")
        element("action-edit").tap()
        XCTAssertTrue(boxCard("The first page").waitForExistence(timeout: 10), "the message's card in the box")
        writeAtTheEnd(of: composer, " again")
        try await Task.sleep(for: .seconds(2))
        XCTAssertEqual(composer.value as? String, "the first: \(first) again", "the words corrected")
        XCTAssertTrue(boxCard("The first page").exists, "the card kept")
        app.buttons["send"].tap()
        XCTAssertTrue(message("the first: \(first) again").waitForExistence(timeout: 30), "the correction")
        let kept = try await corrected(by: wim, in: roomId, to: "the first: \(first) again")
        XCTAssertEqual((kept["m.url_previews"] as? [[String: Any]])?.first?["og:title"] as? String, "The first page", "kept: \(kept)")
        let firstAsked = try await asked("first")
        XCTAssertEqual(firstAsked, 1, "the server not asked again")

        // Corrected to another link: that one's card, fetched for it.
        let second = "https://glass.example.org/second\(run)"
        press(message("the first: \(first) again"), until: element("action-edit"), "a correction offered")
        element("action-edit").tap()
        XCTAssertTrue(boxCard("The first page").waitForExistence(timeout: 10), "the message's card in the box")
        empty(composer)
        composer.typeText("now the second: \(second)")
        XCTAssertTrue(boxCard("The second page").waitForExistence(timeout: 30), "the second link's card")
        app.buttons["send"].tap()
        XCTAssertTrue(message("now the second: \(second)").waitForExistence(timeout: 30), "the second correction")
        let renewed = try await corrected(by: wim, in: roomId, to: "now the second: \(second)")
        XCTAssertEqual((renewed["m.url_previews"] as? [[String: Any]])?.first?["og:title"] as? String, "The second page",
                       "renewed: \(renewed)")
        let secondAsked = try await asked("second")
        XCTAssertEqual(secondAsked, 1, "asked once, for the new link")

        // A correction given up whose words were those the box had: the box's card is back.
        composer.tap()
        composer.typeText("now the second: \(second)")
        XCTAssertTrue(boxCard("The second page").waitForExistence(timeout: 30), "the card of what is written")
        press(message("now the second: \(second)"), until: element("action-edit"), "a correction offered")
        element("action-edit").tap()
        XCTAssertTrue(element("drafting").waitForExistence(timeout: 10), "the correction begun")
        element("draft-cancel").tap()
        XCTAssertTrue(element("drafting").waitForNonExistence(timeout: 10), "the correction given up")
        try await Task.sleep(for: .seconds(3))
        XCTAssertEqual(composer.value as? String, "now the second: \(second)", "the words back")
        XCTAssertTrue(boxCard("The second page").exists, "the box's card back")

        // One that could not be had says so, and is had when tried again.
        empty(composer)
        let mended = "https://glass.example.org/mend\(run)"
        composer.typeText("this one: \(mended)")
        let failed = element("preview-failed")
        XCTAssertTrue(failed.waitForExistence(timeout: 30), "none could be had")
        XCTAssertTrue(showing("Could not get a preview.").exists, "said so")
        shot("box-preview-failed")
        element("try-preview-again").tap()
        XCTAssertTrue(boxCard("The mended page").waitForExistence(timeout: 30), "had when tried again")
        XCTAssertFalse(failed.exists, "no longer said to have failed")

        // Sent while the server takes nothing: not sent, and with its own card.
        rules.append(try await askProxy(proxy, "POST", "/_proxy/rules", [
            "action": "fail", "method": "PUT", "path": "/send/m\\.room\\.message", "body": "this one", "status": 413, "times": 1,
        ]))
        app.buttons["send"].tap()
        XCTAssertTrue(element("not-sent").waitForExistence(timeout: 60), "said not to be sent")
        let own = app.descendants(matching: .any)
            .matching(NSPredicate(format: "identifier == 'link-card' AND label CONTAINS 'The mended page'")).firstMatch
        XCTAssertTrue(own.waitForExistence(timeout: 30), "the card of the message not sent")
        shot("unsent-with-preview")
        for rule in rules {
            if let id = (rule as? [String: Any])?["id"] { _ = try await askProxy(proxy, "DELETE", "/_proxy/rules/\(id)") }
        }
    }

    /// A homeserver that says it makes no previews of links (`m.preview_url`, Matrix 1.20) is
    /// asked for none, and the box offers none: in a room it can read no card comes and none is
    /// said to have failed, and in an encrypted room there is no offer. A preview that came along
    /// with someone else's message still shows. (Where the server says nothing of previews the
    /// box offers one, as `testALinksPreviewGoesAlongWithItsMessage` shows.) As the web's and
    /// Android's tests of the same.
    func testWhereTheServerMakesNoPreviewsNoneIsAskedForOrOffered() async throws {
        let lab = try Lab()
        guard let proxy = labProxy() else { throw XCTSkip("no lab proxy: run the tests through scripts/ios.sh test") }
        let run = Lab.run
        // Answered all the same, should the server be asked: then it shows.
        let pages = "/media/preview_url.*glass\\.example\\.org(/|%2[Ff])unmade\(run)"
        let rule = try await askProxy(proxy, "POST", "/_proxy/rules", [
            "action": "answer", "path": pages, "json": ["og:title": "Asked all the same"],
        ]) as? [String: Any]
        let me = "pia\(run)"
        try await lab.register(me, "pia-secret-1")
        let bo = try await lab.register("bo\(run)", "bo-secret-1", signedIn: true)
        let myId = "@\(me):\(bo.server)"
        let open = "Unmade \(run)"
        let openId = try await bo.createRoom(named: open, invite: [myId])
        // Bo's app sent this one's preview along, from his own server.
        let along = "https://glass.example.org/unmade\(run)/along"
        try await bo.sendEvent("m.room.message", [
            "msgtype": "m.text", "body": "along: \(along)",
            "m.url_previews": [["matrix:matched_url": along, "og:title": "Came along"]],
        ], to: openId)
        let bare = "bare: https://glass.example.org/unmade\(run)/bare"
        try await bo.send(bare, to: openId)

        signIn(Lab(through: proxy), me, "pia-secret-1")
        try await previewsSaid(proxy, for: me, false)
        accept(open, saying: bare)
        let composer = element("composer")
        XCTAssertTrue(composer.waitForExistence(timeout: 30), "the box to write in")
        notNowToSavingThePassword(seconds: 0)
        let given = app.descendants(matching: .any)
            .matching(NSPredicate(format: "identifier == 'link-card' AND label CONTAINS 'Came along'")).firstMatch
        XCTAssertTrue(given.waitForExistence(timeout: 30), "the preview that came along")

        // Written in a room the server can read: no card comes, and none is said to have failed.
        let written = "see https://glass.example.org/unmade\(run)/open"
        composer.tap()
        composer.typeText(written)
        try await Task.sleep(for: .seconds(3))
        XCTAssertFalse(element("outgoing-preview").exists, "no card above the box")
        XCTAssertFalse(element("preview-failed").exists, "none said to have failed")
        app.buttons["send"].tap()
        XCTAssertTrue(message(written).waitForExistence(timeout: 30), "the message sent")
        try await Task.sleep(for: .seconds(2))
        XCTAssertEqual(app.descendants(matching: .any).matching(identifier: "link-card").count, 1,
                       "one card, the one that came along")

        // Written in an encrypted room: no offer.
        back()
        let locked = "Unmade sealed \(run)"
        _ = try await bo.createSealedRoom(named: locked, invite: [myId])
        expandSection("Invites")
        let accept = app.buttons["accept \(locked)"]
        XCTAssertTrue(accept.waitForExistence(timeout: 60), "the invitation to \(locked)")
        tap(accept, until: composer, "the conversation of \(locked)")
        composer.tap()
        composer.typeText("sealed https://glass.example.org/unmade\(run)/sealed")
        try await Task.sleep(for: .seconds(3))
        XCTAssertFalse(element("add-preview").exists, "no preview offered")
        XCTAssertFalse(element("preview-failed").exists, "none said to have failed")
        shot("box-no-preview-offer")
        let asked = (try await askProxy(proxy, "POST", "/_proxy/log", ["path": pages]) as? [Any])?.count ?? -1
        XCTAssertEqual(asked, 0, "the server was asked for no preview")
        if let id = rule?["id"] { _ = try await askProxy(proxy, "DELETE", "/_proxy/rules/\(id)") }
    }

    /// What `who` reads the message whose words were corrected to `body` to be now: the
    /// correction's new content.
    private func corrected(by who: Someone, in roomId: String, to body: String) async throws -> [String: Any] {
        for _ in 0..<60 {
            let found = try await who.events(in: roomId)
                .compactMap { ($0["content"] as? [String: Any])?["m.new_content"] as? [String: Any] }
                .first { $0["body"] as? String == body }
            if let found { return found }
            try await Task.sleep(for: .milliseconds(500))
        }
        XCTFail("the correction to \(body) never reached the server")
        return [:]
    }

    /// Whether `field` has the keyboard: the cursor then stands after what the box was given.
    private func focused(_ field: XCUIElement) -> Bool {
        (field.value(forKey: "hasKeyboardFocus") as? Bool) ?? false
    }

    /// Types `text` into `field` after what it holds. Where it has the keyboard, without a
    /// touch: one on a word iOS does not know (a link's last letters) selects that word, and
    /// what is typed then takes its place. Else a touch at the foot of its far end.
    private func writeAtTheEnd(of field: XCUIElement, _ text: String) {
        if !focused(field) { field.coordinate(withNormalizedOffset: CGVector(dx: 0.97, dy: 0.95)).tap() }
        field.typeText(text)
    }

    /// Empties `field`, from its end (as `writeAtTheEnd` comes to it).
    private func empty(_ field: XCUIElement) {
        let typed = field.value as? String ?? ""
        guard !typed.isEmpty else { return }
        if !focused(field) { field.coordinate(withNormalizedOffset: CGVector(dx: 0.97, dy: 0.95)).tap() }
        field.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: typed.count + 2))
        XCTAssertEqual(field.value as? String ?? "", "", "the box emptied")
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
