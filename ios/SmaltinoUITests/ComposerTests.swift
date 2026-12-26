import AVFoundation
import ImageIO
import UIKit
import UniformTypeIdentifiers
import XCTest

/// The box a message is written in: its form, the formatting bar, someone named standing as
/// a pill, commands, a photo or a video taken from the app, a picture pasted in, and a HEIC
/// photo that goes as JPEG. The other side
/// acts through the API, and what the app sent is looked for there.
final class ComposerTests: RoomTest {
    /// The formatting bar, from the panel behind the plus: a mark around what is selected, and
    /// away again; a list made of lines; a link with its address to type. What is sent is
    /// formatted.
    func testTheFormattingBarMarksWhatIsSelected() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "bea\(run)"
        let mine = try await lab.register(me, "bea-secret-1", signedIn: true)
        let cal = try await lab.register("cal\(run)", "cal-secret-1", signedIn: true)
        let room = "Marks \(run)"
        let roomId = try await cal.createRoom(named: room, invite: [mine.userId])
        try await cal.send("how do I fire it?", to: roomId)

        signIn(lab, me, "bea-secret-1")
        accept(room, saying: "how do I fire it?")
        let composer = element("composer")
        let typed = { composer.value as? String ?? "" }

        tap(element("attach"), until: element("attach-formatting"), "the panel behind the plus")
        tap(element("attach-formatting"), until: element("format-bar"), "the formatting bar")
        XCTAssertTrue(element("format-close").isHittable, "its cross in sight, beside the marks")
        composer.tap()
        composer.typeText("glaze the kiln")
        // The bar stands between the box and the keyboard.
        XCTAssertGreaterThanOrEqual(element("format-bold").frame.minY, composer.frame.maxY - 1, "the bar under the box")
        // A word selected (two touches on it), and a mark around it.
        selectFirstWord(of: composer)
        element("format-bold").tap()
        try await eventually("bold") { typed() == "**glaze** the kiln" }
        shot("formatting")
        // Chosen again: away again, the word still selected, so that another mark can follow.
        element("format-bold").tap()
        try await eventually("bold no more") { typed() == "glaze the kiln" }
        element("format-italic").tap()
        try await eventually("italic") { typed() == "_glaze_ the kiln" }
        element("format-italic").tap()
        element("format-strike").tap()
        try await eventually("struck through") { typed() == "~~glaze~~ the kiln" }
        element("format-strike").tap()
        element("format-underline").tap()
        try await eventually("underlined") { typed() == "<u>glaze</u> the kiln" }
        element("format-underline").tap()
        element("format-code").tap()
        try await eventually("code") { typed() == "`glaze` the kiln" }
        element("format-code").tap()
        try await eventually("as it was") { typed() == "glaze the kiln" }
        // A link: the words as the link's, and the address selected, to type over.
        element("format-link").tap()
        try await eventually("a link, its address to type") { typed() == "[glaze](https://) the kiln" }
        composer.typeText("https://example.org/glaze")
        try await eventually("the address typed over") { typed() == "[glaze](https://example.org/glaze) the kiln" }
        app.buttons["send"].tap()
        try await eventually("sent as a link") {
            try await cal.events(in: roomId).contains { formattedBody($0).contains("<a href=\"https://example.org/glaze\">glaze</a> the kiln") }
        }

        // With nothing selected a mark stands where the cursor is, to write between.
        composer.tap()
        composer.typeText("fire it ")
        element("format-bold").tap()
        try await eventually("marks to write between") { typed() == "fire it ****" }
        composer.typeText("slowly")
        try await eventually("written between them") { typed() == "fire it **slowly**" }
        app.buttons["send"].tap()
        try await eventually("sent formatted") {
            try await cal.events(in: roomId).contains { formattedBody($0).contains("fire it <strong>slowly</strong>") }
        }
        XCTAssertTrue(message("fire it slowly").waitForExistence(timeout: 30), "and shown formatted here: the marks gone")

        // Underlined: not in the plain text; to correct it, there again with its marks.
        composer.tap()
        composer.typeText("quench it")
        selectFirstWord(of: composer)
        element("format-underline").tap()
        try await eventually("underlined again") { typed() == "<u>quench</u> it" }
        app.buttons["send"].tap()
        try await eventually("sent underlined, in words without marks") {
            try await cal.events(in: roomId).contains {
                formattedBody($0) == "<u>quench</u> it" && ($0["content"] as? [String: Any])?["body"] as? String == "quench it"
            }
        }
        let quench = message("quench it")
        XCTAssertTrue(quench.waitForExistence(timeout: 30), "and here")
        shot("underlined")
        press(quench, until: app.buttons["Edit"], "what can be done with it")
        app.buttons["Edit"].tap()
        try await eventually("its words with the marks") { typed() == "<u>quench</u> it" }
        element("draft-cancel").tap()
        try await eventually("an empty box") { typed().isEmpty || typed() == composer.placeholderValue }

        // Lists and a quotation are made of lines: the line the cursor is on, or every line
        // that what is selected touches.
        composer.tap()
        composer.typeText("cobalt\npotash")
        element("format-quote").tap()
        try await eventually("the cursor's line, quoted") { typed() == "cobalt\n> potash" }
        element("format-quote").tap()
        try await eventually("and not") { typed() == "cobalt\npotash" }
        selectAll(of: composer)
        element("format-bullets").tap()
        try await eventually("a list of both lines") { typed() == "- cobalt\n- potash" }
        shot("formatting-list")
        element("format-bullets").tap()
        try await eventually("no list") { typed() == "cobalt\npotash" }
        element("format-numbers").tap()
        try await eventually("a numbered list") { typed() == "1. cobalt\n2. potash" }
        app.buttons["send"].tap()
        try await eventually("sent as a numbered list") {
            try await cal.events(in: roomId).contains {
                let sent = formattedBody($0).replacingOccurrences(of: "\n", with: "")
                return sent.contains("<ol><li>cobalt</li><li>potash</li></ol>")
            }
        }

        // The bar is put away where it came from, or by its own cross.
        tap(element("attach"), until: element("attach-formatting"), "the panel behind the plus, again")
        XCTAssertTrue(element("attach-formatting").isSelected, "Formatting, lit while the bar is up")
        element("attach-formatting").tap()
        XCTAssertTrue(element("format-bar").waitForNonExistence(timeout: 10), "the bar gone")
    }

    /// Something hidden (a spoiler) that is written here: `||` around words, from the formatting
    /// bar or typed, or `/spoiler` for all of a message. Its words are not in the plain text,
    /// which other apps show; it is covered in the conversation; and it is corrected with its
    /// marks. As on the web and Android.
    func testWhatIsHiddenAsItIsWrittenIsHiddenOnceItIsSent() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "eva\(run)"
        let mine = try await lab.register(me, "eva-secret-1", signedIn: true)
        let fay = try await lab.register("fay\(run)", "fay-secret-1", signedIn: true)
        let room = "Twists \(run)"
        let roomId = try await fay.createRoom(named: room, invite: [mine.userId])
        try await fay.send("how does it end?", to: roomId)

        signIn(lab, me, "eva-secret-1")
        accept(room, saying: "how does it end?")
        let composer = element("composer")
        let typed = { composer.value as? String ?? "" }
        /// What the other gets: a message with this plain text, and this formatting.
        func got(_ what: String, _ plain: String, _ html: String) async throws {
            try await eventually(what) {
                try await fay.events(in: roomId).contains {
                    formattedBody($0) == html && ($0["content"] as? [String: Any])?["body"] as? String == plain
                }
            }
        }

        tap(element("attach"), until: element("attach-formatting"), "the panel behind the plus")
        tap(element("attach-formatting"), until: element("format-bar"), "the formatting bar")
        composer.tap()
        composer.typeText("Oskar did it")
        selectFirstWord(of: composer)
        let mark = element("format-spoiler")
        XCTAssertEqual(mark.label, "Spoiler")
        mark.tap()
        try await eventually("hidden") { typed() == "||Oskar|| did it" }
        XCTAssertTrue(element("format-close").isHittable, "the bar's cross in sight, beside the marks")
        shot("spoiler-bar")
        mark.tap()
        try await eventually("hidden no more") { typed() == "Oskar did it" }
        mark.tap()
        try await eventually("hidden again") { typed() == "||Oskar|| did it" }
        app.buttons["send"].tap()
        try await got("the words in the formatting alone", "[Spoiler] did it", "<span data-mx-spoiler>Oskar</span> did it")
        let sent = message("did it")
        XCTAssertTrue(sent.waitForExistence(timeout: 30), "and here")
        XCTAssertTrue(sent.label.contains("hidden text did it"), "covered here too: \(sent.label)")
        XCTAssertFalse(sent.label.contains("Oskar"), "its words read out: \(sent.label)")
        shot("spoiler-sent")

        // Corrected with its marks, and hidden again.
        press(sent, until: element("action-edit"), "what can be done with it")
        element("action-edit").tap()
        composerHolds("||Oskar|| did it", "its words with the marks")
        composer.typeText(" after all")
        app.buttons["send"].tap()
        XCTAssertTrue(message("hidden text did it after all").waitForExistence(timeout: 30), "corrected, and hidden still")

        // Whole lines: marks on lines of their own, which leave a list one.
        composer.tap()
        composer.typeText("cobalt\npotash")
        selectAll(of: composer)
        mark.tap()
        try await eventually("both lines hidden") { typed() == "||\ncobalt\npotash\n||" }
        // (With the marks among what is selected they are taken away as well.)
        selectAll(of: composer)
        mark.tap()
        try await eventually("as they were") { typed() == "cobalt\npotash" }
        app.buttons["send"].tap()
        XCTAssertTrue(message("potash").waitForExistence(timeout: 30), "sent as it was")

        // The command, for all of a message.
        composer.tap()
        composer.typeText("/spoiler if a || b, it breaks")
        app.buttons["send"].tap()
        try await got("all of it hidden", "[Spoiler]", "<span data-mx-spoiler>if a || b, it breaks</span>")
    }

    /// Someone named in the message being written stands as a pill there too, as in the
    /// message, wherever the cursor stood; and the mention in the message shows their picture.
    func testSomeoneNamedStandsAsAPillInTheBoxAndWithTheirPictureInTheMessage() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "dov\(run)"
        let mine = try await lab.register(me, "dov-secret-1", signedIn: true)
        let hal = try await lab.register("hal\(run)", "hal-secret-1", signedIn: true)
        // Hal's picture: of one loud colour, to be found by.
        try await hal.setPicture(pngOf(.magenta, width: 64, height: 64), mime: "image/png")
        let room = "Lids \(run)"
        let roomId = try await hal.createRoom(named: room, invite: [mine.userId])
        try await hal.send("who shut the lid?", to: roomId)

        signIn(lab, me, "dov-secret-1")
        accept(room, saying: "who shut the lid?")
        let composer = element("composer")
        // The colour of a pill, as the theme has it by day.
        let pill = UIColor(red: 0x7e / 255.0, green: 0x57 / 255.0, blue: 0x0f / 255.0, alpha: 1)

        // Written first, and the name put before it: what counts is where the cursor stands.
        composer.tap()
        composer.typeText("shut it")
        XCTAssertFalse(showsColour(pill, in: composer.frame, places: 12), "no pill in the box yet")
        composerCursor(toEnd: false)
        composer.typeText("@ha")
        let offered = app.buttons.matching(NSPredicate(format: "identifier BEGINSWITH 'person hal'")).firstMatch
        XCTAssertTrue(offered.waitForExistence(timeout: 30), "Hal offered")
        offered.tap()
        composerHolds("@hal\(run) shut it", "named in full, before what was written")
        try await eventually("as a pill in the box") { self.showsColour(pill, in: composer.frame, places: 12) }
        shot("pill-in-the-box")
        // The cursor stands behind the name: what is typed now goes there.
        composer.typeText("surely ")
        composerHolds("@hal\(run) surely shut it", "written behind the name")
        app.buttons["send"].tap()
        XCTAssertFalse(showsColour(pill, in: composer.frame, places: 12), "the box empty again, no pill")
        try await eventually("Hal pointed at") {
            try await hal.events(in: roomId).contains { event in
                let content = event["content"] as? [String: Any]
                let pointed = (content?["m.mentions"] as? [String: Any])?["user_ids"] as? [String] ?? []
                return (content?["body"] as? String)?.contains("surely shut it") == true && pointed == [hal.userId]
            }
        }
        // In the message: the pill, with Hal's picture before it. (One's own message has no
        // sender's picture beside it: what is found is the mention's.)
        let said = message("surely shut it")
        XCTAssertTrue(said.waitForExistence(timeout: 30), "the message here")
        try await eventually("the mention as a pill") { self.showsColour(pill, in: said.frame, places: 12) }
        try await eventually("with Hal's picture") { self.showsColour(.magenta, in: said.frame) }
        // By the name alone, as on Android and the web: the "@" it was written with is not shown.
        XCTAssertTrue(said.label.contains("hal\(run)") && !said.label.contains("@hal\(run)"), "read out by the name: \(said.label)")
        shot("pill-in-the-message")
    }

    /// A name typed out in full and never chosen is a mention where it stands for one person;
    /// one chosen from those offered stays a pill, and a mention, when the conversation is
    /// left with it in the box and opened again. Looked for in the events as the server has them.
    func testANameTypedInFullIsAMentionAndAChosenOneStaysOne() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "ivo\(run)"
        let mine = try await lab.register(me, "ivo-secret-1", signedIn: true)
        let kit = try await lab.register("kit\(run)", "kit-secret-1", signedIn: true)
        let kiln = "Kiln7\(run)"
        _ = try await lab.call("PUT", "/_matrix/client/v3/profile/\(kit.userId)/displayname", ["displayname": kiln], token: kit.token)
        let room = "Kilns \(run)"
        let roomId = try await kit.createRoom(named: room, invite: [mine.userId])
        try await kit.send("the kiln is hot", to: roomId)
        signIn(lab, me, "ivo-secret-1")
        accept(room, saying: "the kiln is hot")
        let composer = element("composer")
        // The colour of a pill, as the theme has it by day.
        let pill = UIColor(red: 0x7e / 255.0, green: 0x57 / 255.0, blue: 0x0f / 255.0, alpha: 1)
        func pointsAtKit(_ words: String) async throws -> Bool {
            try await kit.events(in: roomId).contains { event in
                let content = event["content"] as? [String: Any]
                let pointed = (content?["m.mentions"] as? [String: Any])?["user_ids"] as? [String] ?? []
                let linked = (content?["formatted_body"] as? String)?.contains("https://matrix.to/#/\(kit.userId)") == true
                return content?["body"] as? String == words && pointed == [kit.userId] && linked
            }
        }

        // Typed through the keyboard, the people offered left be.
        composer.tap()
        composer.typeText("@\(kiln) hello")
        composerHolds("@\(kiln) hello", "the name typed out")
        app.buttons["send"].tap()
        try await eventually("the typed name pointing at Kit") { try await pointsAtKit("@\(kiln) hello") }

        // Chosen, then out of the conversation and into it again.
        composer.typeText("ask @Kil")
        let offered = app.buttons.matching(NSPredicate(format: "identifier BEGINSWITH 'person Kiln7'")).firstMatch
        XCTAssertTrue(offered.waitForExistence(timeout: 30), "Kit offered")
        offered.tap()
        composer.typeText("about it")
        composerHolds("ask @\(kiln) about it", "the name chosen, and words after it")
        try await eventually("a pill in the box") { self.showsColour(pill, in: composer.frame, places: 12) }
        back()
        touch(app.buttons["room \(room)"], until: element("composer"), "the conversation again")
        composerHolds("ask @\(kiln) about it", "the words still in the box")
        try await eventually("still a pill in the box") { self.showsColour(pill, in: element("composer").frame, places: 12) }
        shot("pill-kept")
        app.buttons["send"].tap()
        try await eventually("the chosen name pointing at Kit") { try await pointsAtKit("ask @\(kiln) about it") }
    }

    /// A name typed out in full is a pill in the box as soon as it is done, from the first
    /// time, the people offered left be. The app starts anew and opens the room with nothing named in it
    /// before; the name is not the first part of the ID. The message points at that person.
    func testANameTypedOutIsAPillAsSoonAsItIsDone() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "ula\(run)"
        let mine = try await lab.register(me, "ula-secret-1", signedIn: true)
        let kit = try await lab.register("kit\(run)", "kit-secret-1", signedIn: true)
        let lee = try await lab.register("lee\(run)", "lee-secret-1", signedIn: true)
        let kiln = "kiln8\(run)".lowercased()
        let shouted = kiln.uppercased()
        _ = try await lab.call("PUT", "/_matrix/client/v3/profile/\(kit.userId)/displayname", ["displayname": kiln], token: kit.token)
        let room = "Typed \(run)"
        let roomId = try await kit.createRoom(named: room, invite: [mine.userId, lee.userId])
        try await lee.join(roomId)
        try await kit.send("the kiln is hot", to: roomId)
        signIn(lab, me, "ula-secret-1")
        accept(room, saying: "the kiln is hot")
        let composer = element("composer")
        // The colour of a pill, as the theme has it by day.
        let pill = UIColor(red: 0x7e / 255.0, green: 0x57 / 255.0, blue: 0x0f / 255.0, alpha: 1)

        // Still being written, the name is no pill: it might go on.
        composer.tap()
        composer.typeText("@\(kiln)")
        composerHolds("@\(kiln)", "the name typed out")
        XCTAssertFalse(showsColour(pill, in: composer.frame, places: 12), "no pill while the name is written")
        // The space after it makes it one; so does the name in other capitals, where it
        // still stands for one person, with a stop after it.
        composer.typeText(" and @\(shouted), see")
        composerHolds("@\(kiln) and @\(shouted), see", "both names typed out")
        try await eventually("a pill in the box") { self.showsColour(pill, in: composer.frame, places: 12) }
        shot("typed-name-pill")
        app.buttons["send"].tap()
        try await eventually("the typed names pointing at Kit") {
            try await kit.events(in: roomId).contains { event in
                let content = event["content"] as? [String: Any]
                let pointed = (content?["m.mentions"] as? [String: Any])?["user_ids"] as? [String] ?? []
                let links = (content?["formatted_body"] as? String)?.components(separatedBy: "https://matrix.to/#/\(kit.userId)").count ?? 1
                return content?["body"] as? String == "@\(kiln) and @\(shouted), see" && pointed == [kit.userId] && links == 3
            }
        }
    }

    /// Commands at the start of a message: those that act on the room are done and not
    /// sent; what one may not do is said, and what was written is back in the box; "/help"
    /// lists them; "/join" leads to a room and "/part" out of one.
    func testCommandsAreDoneAndNotSent() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "eve\(run)"
        let mine = try await lab.register(me, "eve-secret-1", signedIn: true)
        let finn = try await lab.register("finn\(run)", "finn-secret-1", signedIn: true)
        let gia = try await lab.register("gia\(run)", "gia-secret-1", signedIn: true)
        let room = "Orders \(run)"
        let roomId = try await finn.createRoom(named: room, invite: [mine.userId])
        try await finn.send("the room is yours to run", to: roomId)
        let elsewhere = "Annex \(run)"
        let annexId = try await finn.createPublicRoom(named: elsewhere, alias: "annex\(run)")

        signIn(lab, me, "eve-secret-1")
        accept(room, saying: "the room is yours to run")
        let composer = element("composer")
        func command(_ words: String) {
            composer.tap()
            composer.typeText(words)
            app.buttons["send"].tap()
        }

        // Not hers to change yet: said, and what was written is back in the box.
        command("/topic Stoneware only")
        try await eventually("the refusal said, the words back in the box", seconds: 30) {
            composer.value as? String == "/topic Stoneware only"
        }
        let topicBefore = try await finn.state("m.room.topic", in: roomId)
        XCTAssertNil(topicBefore?["topic"], "nothing changed")
        shot("command-refused")
        // Once she may, the same words are done.
        try await finn.promote(mine.userId, in: roomId)
        try await eventually("the topic set, the box empty", seconds: 60) {
            if composer.value as? String == "/topic Stoneware only" { self.app.buttons["send"].tap() }
            return try await finn.state("m.room.topic", in: roomId)?["topic"] as? String == "Stoneware only"
        }
        try await eventually("the box empty") { (composer.value as? String ?? "").isEmpty }
        let saidAfter = try await finn.messages(in: roomId)
        XCTAssertFalse(saidAfter.contains { $0.contains("/topic") }, "done, not said: \(saidAfter)")

        // Someone invited.
        command("/invite \(gia.userId)")
        try await eventually("Gia invited") { try await finn.invited(in: roomId).contains(gia.userId) }

        // What changes what is sent still does.
        command("/me opens the kiln")
        try await eventually("said as something done") {
            try await finn.events(in: roomId).contains { event in
                let content = event["content"] as? [String: Any]
                return content?["msgtype"] as? String == "m.emote" && content?["body"] as? String == "opens the kiln"
            }
        }

        // "/help" lists them all.
        command("/help")
        let listed = app.descendants(matching: .any).matching(NSPredicate(format: "identifier == 'command' AND label BEGINSWITH '/topic'")).firstMatch
        XCTAssertTrue(app.navigationBars["Commands"].waitForExistence(timeout: 30), "the list of commands")
        XCTAssertTrue(app.descendants(matching: .any).matching(identifier: "command").count >= 5, "command after command")
        shot("commands")
        _ = listed.exists
        // Closed at the bar's start, where every sheet has its way out.
        let bar = app.navigationBars["Commands"]
        let close = app.buttons["commands-close"]
        looks(close.frame.maxX < bar.frame.midX, "Close at the start of the bar: \(close.frame), the bar \(bar.frame)")
        close.tap()
        XCTAssertTrue(app.navigationBars["Commands"].waitForNonExistence(timeout: 10), "the list closed")

        // "/join" leads to the room it joined.
        command("/join #annex\(run):\(finn.server)")
        try await eventually("in the other room, at the server", seconds: 60) { try await finn.joined(in: annexId).contains(mine.userId) }
        XCTAssertTrue(app.staticTexts[elsewhere].waitForExistence(timeout: 30), "and the app shows it")
        // "/part" leaves it, and its conversation with it.
        try await eventually("the box of the room joined") { self.element("composer").exists }
        command("/part")
        try await eventually("out of the room, at the server", seconds: 60) { try await !finn.joined(in: annexId).contains(mine.userId) }
        XCTAssertTrue(app.buttons["room \(room)"].waitForExistence(timeout: 30), "the list of rooms again")
    }

    /// A photo and a video taken from the app, from the panel behind the plus; and a picture
    /// pasted in. (A simulator has no camera: started with `--camera-stand-in` the app makes
    /// what a camera would hand it, a photo lying on its side and a second of video at 1920
    /// by 1080, and everything after the camera's own screen is as on a device.)
    func testAPhotoAndAVideoAreTakenAndAPictureIsPastedIn() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "ines\(run)"
        let mine = try await lab.register(me, "ines-secret-1", signedIn: true)
        let jos = try await lab.register("jos\(run)", "jos-secret-1", signedIn: true)
        let room = "Shots \(run)"
        let roomId = try await jos.createRoom(named: room, invite: [mine.userId])
        try await jos.send("show me the shelf", to: roomId)

        app.launchArguments += ["--camera-stand-in"]
        signIn(lab, me, "ines-secret-1")
        accept(room, saying: "show me the shelf")
        let composer = element("composer")
        let media = { (kind: String) in
            try await jos.events(in: roomId).compactMap { $0["content"] as? [String: Any] }.filter { $0["msgtype"] as? String == kind }
        }

        // A photo: laid ready as a picked file is, by a name of its own; sent upright, as
        // its orientation note says (it lay on its side, 64 by 48).
        tap(element("attach"), until: element("attach-photo"), "the panel behind the plus")
        element("attach-photo").tap()
        XCTAssertTrue(element("picked").waitForExistence(timeout: 30), "the photo, ready above the box")
        XCTAssertTrue(showing("photo-").exists, "by a name of its own")
        shot("photo-taken")
        app.buttons["send"].tap()
        try await eventually("the photo at Jos, upright") {
            try await media("m.image").contains { sent in
                let info = sent["info"] as? [String: Any]
                return (sent["body"] as? String)?.hasPrefix("photo-") == true && info?["w"] as? Int == 48 && info?["h"] as? Int == 64
            }
        }

        // A video: the same way; larger than 720p, it goes as 720p, as an MP4.
        tap(element("attach"), until: element("attach-video"), "the panel behind the plus")
        element("attach-video").tap()
        XCTAssertTrue(element("picked").waitForExistence(timeout: 60), "the video, ready above the box")
        XCTAssertTrue(showing("video-").exists, "by a name of its own")
        app.buttons["send"].tap()
        try await eventually("the video at Jos, with its shape, its length and its still picture", seconds: 60) {
            try await media("m.video").contains { sent in
                let info = sent["info"] as? [String: Any]
                guard (sent["body"] as? String)?.hasPrefix("video-") == true else { return false }
                XCTAssertEqual(info?["mimetype"] as? String, "video/mp4")
                XCTAssertEqual(info?["w"] as? Int, 1280)
                XCTAssertEqual(info?["h"] as? Int, 720)
                XCTAssertTrue((500...1500).contains(info?["duration"] as? Int ?? 0), "about a second: \(String(describing: info?["duration"]))")
                XCTAssertNotNil(info?["thumbnail_info"], "its still picture")
                return true
            }
        }

        // A picture pasted in: taken like a file that was picked, and sent as what it is.
        UIPasteboard.general.setData(turningGif, forPasteboardType: UTType.gif.identifier)
        paste()
        XCTAssertTrue(element("picked").waitForExistence(timeout: 30), "the pasted picture, ready above the box")
        XCTAssertTrue(showing(".gif").exists, "as the GIF it is")
        shot("pasted")
        composer.typeText("pasted in")
        app.buttons["send"].tap()
        try await eventually("the GIF at Jos, with its words") {
            try await media("m.image").contains { sent in
                let info = sent["info"] as? [String: Any]
                return sent["body"] as? String == "pasted in" && info?["mimetype"] as? String == "image/gif"
                    && info?["w"] as? Int == 32 && info?["h"] as? Int == 24
            }
        }

        // Reply to that image by pasting a second one without a caption.
        let events = try await jos.events(in: roomId)
        let target = try XCTUnwrap(events.first { ($0["content"] as? [String: Any])?["body"] as? String == "pasted in" }?["event_id"] as? String)
        XCTAssertTrue(message("pasted in").waitForExistence(timeout: 30), "the pasted picture's words here")
        press(message("pasted in"), until: element("action-reply"), "what can be done with the message")
        element("action-reply").tap()
        XCTAssertTrue(element("drafting").waitForExistence(timeout: 10), "answering")
        UIPasteboard.general.setData(turningGif, forPasteboardType: UTType.gif.identifier)
        paste()
        XCTAssertTrue(element("picked").waitForExistence(timeout: 30))
        XCTAssertTrue(app.buttons["send"].isEnabled)
        app.buttons["send"].tap()
        try await eventually("the pasted GIF answers the selected image") {
            try await media("m.image").contains { image in
                let relation = image["m.relates_to"] as? [String: Any]
                return (relation?["m.in_reply_to"] as? [String: Any])?["event_id"] as? String == target
                    && (image["info"] as? [String: Any])?["mimetype"] as? String == "image/gif"
            }
        }
    }

    /// With "Send pictures smaller" switched off a picture goes as it is, but for a HEIC
    /// photo, which Chrome and Firefox cannot show: it goes as JPEG, at its full size,
    /// upright, without the camera's notes. (Pasted in: the simulator's library has no HEIC
    /// photo, and what comes of a photo is the same whichever way it came.)
    func testAHeicPhotoGoesAsJpegWhenPicturesGoAsTheyAre() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "kai\(run)"
        let mine = try await lab.register(me, "kai-secret-1", signedIn: true)
        let lena = try await lab.register("lena\(run)", "lena-secret-1", signedIn: true)
        let room = "Field \(run)"
        let roomId = try await lena.createRoom(named: room, invite: [mine.userId])
        try await mine.join(roomId)
        try await lena.send("a photo of the field?", to: roomId)
        let heic = try XCTUnwrap(sidewaysHeic(), "a HEIC photo, made here")

        signIn(lab, me, "kai-secret-1")
        openSettings("conversations")
        flip("send-smaller")
        XCTAssertFalse(isOn(toggle("send-smaller")), "pictures go as they are")
        closeAccount()
        let row = app.buttons["room \(room)"]
        XCTAssertTrue(row.waitForExistence(timeout: 60), "the room, in the list")
        tap(row, until: message("a photo of the field?"), "Lena's message")

        UIPasteboard.general.setData(heic, forPasteboardType: UTType.heic.identifier)
        paste()
        XCTAssertTrue(element("picked").waitForExistence(timeout: 30), "the photo, ready above the box")
        XCTAssertTrue(showing(".jpg").exists, "named as the JPEG it goes as")
        shot("heic-ready")
        app.buttons["send"].tap()
        var address = ""
        try await eventually("the photo at Lena, as JPEG, upright, at its full size", seconds: 60) {
            guard let sent = try await lena.events(in: roomId).compactMap({ $0["content"] as? [String: Any] })
                .first(where: { $0["msgtype"] as? String == "m.image" }) else { return false }
            let info = sent["info"] as? [String: Any] ?? [:]
            XCTAssertEqual(info["mimetype"] as? String, "image/jpeg")
            XCTAssertEqual(info["w"] as? Int, 48, "upright: as wide as it was high")
            XCTAssertEqual(info["h"] as? Int, 64)
            XCTAssertTrue((sent["body"] as? String)?.hasSuffix(".jpg") == true, "\(String(describing: sent["body"]))")
            address = sent["url"] as? String ?? ""
            return true
        }
        // The file itself: a JPEG of 48 by 64 that needs no turning, and says nothing of
        // where it was taken.
        let file = try await lena.media(address)
        let source = try XCTUnwrap(CGImageSourceCreateWithData(file as CFData, nil))
        XCTAssertEqual(CGImageSourceGetType(source) as String?, UTType.jpeg.identifier)
        let properties = CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [CFString: Any] ?? [:]
        XCTAssertEqual(properties[kCGImagePropertyPixelWidth] as? Int, 48)
        XCTAssertEqual(properties[kCGImagePropertyPixelHeight] as? Int, 64)
        XCTAssertEqual(properties[kCGImagePropertyOrientation] as? Int ?? 1, 1, "no turning left to do")
        XCTAssertNil(properties[kCGImagePropertyGPSDictionary], "no place: \(properties)")
    }

    /// A film in HEVC goes as H.264 also where it is no larger than 720p, at its own size: many
    /// browsers cannot play HEVC. (A film taken: the camera's stand-in gives the sample.)
    func testASmallFilmInHevcGoesAsH264() async throws {
        try await sendsAFilm("hevc.mp4", width: 640, height: 360)
    }

    /// And one in HDR, as many phones film, goes as 720p in H.264 with ordinary colours.
    func testAFilmInHdrGoesAsH264WithOrdinaryColours() async throws {
        try await sendsAFilm("hdr.mp4", width: 1280, height: 720)
    }

    private func sendsAFilm(_ name: String, width: Int, height: Int) async throws {
        try MediaSamples.here()
        let film = MediaSamples.folder.deletingLastPathComponent().appendingPathComponent("video/\(name)")
        let lab = try Lab()
        let run = Lab.run
        let me = "wendel\(run)"
        let mine = try await lab.register(me, "wendel-secret-1", signedIn: true)
        let ilse = try await lab.register("ilse\(run)", "ilse-secret-1", signedIn: true)
        let room = "Films \(run)"
        let roomId = try await ilse.createRoom(named: room, invite: [mine.userId])
        try await mine.join(roomId)
        try await ilse.send("any films?", to: roomId)
        app.launchArguments += ["--camera-stand-in", "--camera-video", film.path]
        signIn(lab, me, "wendel-secret-1")
        let row = app.buttons["room \(room)"]
        XCTAssertTrue(row.waitForExistence(timeout: 60), "the room, in the list")
        tap(row, until: message("any films?"), "Ilse's message")
        tap(element("attach"), until: element("attach-video"), "the panel behind the plus")
        element("attach-video").tap()
        XCTAssertTrue(element("picked").waitForExistence(timeout: 60), "\(name), ready above the box")
        app.buttons["send"].tap()
        var content: [String: Any] = [:]
        try await eventually("\(name) at Ilse", seconds: 60) {
            content = try await ilse.events(in: roomId).compactMap { $0["content"] as? [String: Any] }
                .first { $0["msgtype"] as? String == "m.video" } ?? [:]
            return !content.isEmpty
        }
        let info = content["info"] as? [String: Any]
        XCTAssertEqual(info?["mimetype"] as? String, "video/mp4")
        XCTAssertEqual(info?["w"] as? Int, width)
        XCTAssertEqual(info?["h"] as? Int, height)
        let file = FileManager.default.temporaryDirectory.appendingPathComponent("\(UUID().uuidString).mp4")
        try await ilse.media(content["url"] as? String ?? "").write(to: file)
        defer { try? FileManager.default.removeItem(at: file) }
        let tracks = try await AVURLAsset(url: file).loadTracks(withMediaType: .video)
        let formats = try await XCTUnwrap(tracks.first, "a picture in it").load(.formatDescriptions)
        XCTAssertEqual(formats.map(\.mediaSubType), [.h264], "how \(name) went")
        for format in formats {
            let transfer = format.extensions[.transferFunction]?.propertyListRepresentation as? String
            XCTAssertTrue([nil, kCMFormatDescriptionTransferFunction_ITU_R_709_2 as String].contains(transfer), "its colours: \(transfer ?? "")")
        }
    }

    /// What is sent says nothing of where, when and by whom it was made (MediaMetadata):
    /// samples from tests/fixtures/metadata, pasted (a video taken: the camera's stand-in gives
    /// the sample), as the server keeps them. A photo made smaller is made anew; with pictures
    /// going as they are, each goes as it was but for its metadata, and a turned photo upright.
    /// So does a video as an iPhone records one, with the place moment by moment in a track of
    /// its own. (MediaMetadataTests strips every sample, without a server.)
    func testWhatIsSentSaysNothingOfWhereWhenAndByWhomItWasMade() async throws {
        try MediaSamples.here()
        let expected = try MediaSamples.expected()
        let lab = try Lab()
        let run = Lab.run
        let me = "kai\(run)"
        let mine = try await lab.register(me, "kai-secret-1", signedIn: true)
        let lena = try await lab.register("lena\(run)", "lena-secret-1", signedIn: true)
        let room = "Samples \(run)"
        let roomId = try await lena.createRoom(named: room, invite: [mine.userId])
        try await mine.join(roomId)
        try await lena.send("any samples?", to: roomId)

        app.launchArguments += ["--camera-stand-in", "--camera-video", MediaSamples.folder.appendingPathComponent("timed.mov").path]
        signIn(lab, me, "kai-secret-1")
        var sent = 0
        /// Pastes the sample `name` (or, for a video, takes it with the camera) and sends it;
        /// gives it as it reached Lena, with its message's info.
        func send(_ name: String, _ type: UTType) async throws -> (info: [String: Any], bytes: Data) {
            if type.conforms(to: .movie) {
                tap(element("attach"), until: element("attach-video"), "the panel behind the plus")
                element("attach-video").tap()
            } else {
                UIPasteboard.general.setData(try MediaSamples.data(name), forPasteboardType: type.identifier)
                paste()
            }
            XCTAssertTrue(element("picked").waitForExistence(timeout: 30), "\(name), ready above the box")
            app.buttons["send"].tap()
            sent += 1
            var content: [String: Any] = [:]
            try await eventually("\(name) at Lena", seconds: 60) {
                // (Newest first.)
                let files = try await lena.events(in: roomId).compactMap { $0["content"] as? [String: Any] }
                    .filter { $0["url"] is String }
                guard files.count == sent else { return false }
                content = files[0]
                return true
            }
            let bytes = try await lena.media(content["url"] as? String ?? "")
            for gone in expected[name]?["forbidden"] as? [String] ?? [] {
                XCTAssertFalse(MediaSamples.holds(bytes, gone), "\(name) as sent, without \"\(gone)\"")
            }
            return (content["info"] as? [String: Any] ?? [:], bytes)
        }
        let row = app.buttons["room \(room)"]
        XCTAssertTrue(row.waitForExistence(timeout: 60), "the room, in the list")
        tap(row, until: message("any samples?"), "Lena's message")
        // Made smaller: a new JPEG, which has nothing of the camera's notes.
        _ = try await send("exif.jpg", .jpeg)
        back()
        openSettings("conversations")
        flip("send-smaller")
        XCTAssertFalse(isOn(toggle("send-smaller")), "pictures go as they are")
        closeAccount()
        tap(row, until: message("any samples?"), "Lena's message")
        for (name, type) in [("exif.jpg", UTType.jpeg), ("comment.gif", .gif), ("timed.mov", .quickTimeMovie)] {
            let (_, bytes) = try await send(name, type)
            XCTAssertEqual(bytes, try MediaMetadataTests.clean(MediaSamples.data(name)), "\(name) as sent: as it was, but for its metadata")
        }
        // One whose file is damaged goes in a new one; one that moves is not sent, and why is said.
        _ = try await send("stray.jpg", .jpeg)
        UIPasteboard.general.setData(try MediaSamples.data("cut.webp"), forPasteboardType: UTType.webP.identifier)
        paste()
        let refused = app.staticTexts.containing(NSPredicate(format: "label CONTAINS %@", "can't be sent: the file is damaged")).firstMatch
        XCTAssertTrue(refused.waitForExistence(timeout: 30), "why it is not sent")
        XCTAssertFalse(element("picked").exists, "it does not lie ready")
        // A turned photo goes upright, as it is shown, without even its orientation note.
        let (info, bytes) = try await send("turned.jpg", .jpeg)
        XCTAssertEqual(MediaMetadataTests.orientation(bytes), 1)
        XCTAssertFalse(MediaSamples.holds(bytes, "Exif\0\0"), "no EXIF left")
        XCTAssertEqual(info["w"] as? Int, 48)
        XCTAssertEqual(info["h"] as? Int, 64)
        XCTAssertEqual(info["mimetype"] as? String, "image/jpeg")
    }

    /// Typed into fast while things move around the box: the button that sends cross-fading
    /// in at the first letter and back to the microphone at the last one taken away, the box
    /// growing to where it scrolls, and messages coming in. SwiftUI draws such an animation on
    /// a thread of its own, which can have the box measured in the middle of a keystroke:
    /// that was a crash in UIKit's text layout (ComposerBox.sizeThatFits, 27 Nov 2026). The
    /// app stays, and the box holds what was typed.
    func testTypingFastWhileTheBoxAndItsButtonsMove() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "lars\(run)"
        let mine = try await lab.register(me, "lars-secret-1", signedIn: true)
        let nell = try await lab.register("nell\(run)", "nell-secret-1", signedIn: true)
        let room = "Kilns \(run)"
        let roomId = try await nell.createRoom(named: room, invite: [mine.userId])
        try await nell.send("is the kiln cool yet?", to: roomId)

        signIn(lab, me, "lars-secret-1")
        accept(room, saying: "is the kiln cool yet?")
        let composer = element("composer")
        composer.tap()
        // Seven lines: one more than the box grows to before it scrolls.
        let words = "glaze the kiln\nfire it\nlet it cool\nopen it\nlook\nwait\nagain"
        let away = String(repeating: XCUIKeyboardKey.delete.rawValue, count: (words as NSString).length + 2)
        for round in 0..<12 {
            // (A message from Nell comes in while the next words are typed.)
            if round % 3 == 0 { try await nell.send("still warm \(round)", to: roomId) }
            composer.typeText(words)
            composer.typeText(away)
            XCTAssertEqual(app.state, .runningForeground, "the app, still there after round \(round)")
        }
        XCTAssertTrue(app.buttons["record"].waitForExistence(timeout: 10), "the microphone back, the box empty")
        composer.typeText("cool enough")
        composerHolds("cool enough", "what was typed last, in the box")
        app.buttons["send"].tap()
        try await eventually("sent") { try await nell.messages(in: roomId).contains("cool enough") }
    }

    /// The box under a conversation in WhatsApp's form (ComposerRow.swift): one filled box from the row's start (12 in) to just before the filled
    /// button, 4 from it, which stands outside the box with its square 8 from the screen's
    /// edge; the plus and the emoji inside the box at its foot, the plus at its start and the
    /// emoji at its end, the words between them. The box only grows taller as lines are
    /// added, up to where its words scroll, and is back at one line when they are taken
    /// away: nothing moves sideways and the foot stays where it is. Its ground is the
    /// conversation's surfaceContainerHigh (#ECECEC by day, #242424 by night and in black),
    /// with no edge; the card of what is answered at its top, 8 in, on the conversation's
    /// own ground. Pictures of one line, four lines and an answer in each look
    /// (`composer-one-line-light`, `composer-four-lines-dark`, `composer-reply-black`, …).
    /// The words take a touch over the whole box between the plus and the emoji, 48 high
    /// and more, their words 12 inside it: a touch beside them gives the box the keyboard.
    func testTheBoxOnlyGrowsTallerItsPlusAndEmojiInsideItAtItsFoot() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "lou\(run)"
        let mine = try await lab.register(me, "lou-secret-1", signedIn: true)
        let mo = try await lab.register("mo\(run)", "mo-secret-1", signedIn: true)
        let room = "Letters \(run)"
        let roomId = try await mo.createRoom(named: room, invite: [mine.userId])
        try await mo.send("how did the firing go?", to: roomId)

        signIn(lab, me, "lou-secret-1")
        accept(room, saying: "how did the firing go?")
        let window = app.windows.firstMatch.frame
        let composer = element("composer")
        let box = element("composer-box")
        let plus = element("attach")
        let emoji = element("emoji-button")
        let end = { self.app.buttons["send"].exists ? self.app.buttons["send"] : self.app.buttons["record"] }
        let asked = message("how did the firing go?")

        /// Where the parts stand now: the box, the words, the plus, the emoji, the filled button.
        struct Parts {
            let box, words, plus, emoji, end: CGRect
        }
        /// The parts in their places, as said above: one box, its buttons inside it at its
        /// foot, the words between them, the filled button beside it.
        func inPlace(_ what: String) async throws -> Parts {
            var parts = Parts(box: .zero, words: .zero, plus: .zero, emoji: .zero, end: .zero)
            try await eventually("\(what): the plus and the emoji inside the box at its foot, the filled button beside it") {
                parts = Parts(box: box.frame, words: composer.frame, plus: plus.frame, emoji: emoji.frame, end: end().frame)
                let (b, w) = (parts.box, parts.words)
                let buttons = [parts.plus, parts.emoji, parts.end]
                return abs(b.minX - 12) <= 1 && abs(window.maxX - parts.end.maxX - 8) <= 1
                    && abs(parts.end.minX - b.maxX - 4) <= 1
                    && abs(parts.plus.minX - b.minX) <= 1 && abs(parts.emoji.maxX - b.maxX) <= 1
                    && w.minX >= parts.plus.maxX - 0.5 && w.maxX <= parts.emoji.minX + 0.5
                    && buttons.allSatisfy { abs($0.width - 48) <= 0.5 && abs($0.height - 48) <= 0.5 && abs($0.maxY - b.maxY) <= 1 }
                    && b.height >= 48 - 0.5 && w.minY >= b.minY && w.maxY <= b.maxY
            }
            return parts
        }
        /// That nothing moved sideways from `was`, and the box's foot stayed.
        func sideways(_ now: Parts, _ was: Parts, _ what: String) {
            let said = "\(what): \(now) after \(was)"
            for (a, b, name) in [(now.box, was.box, "box"), (now.words, was.words, "words"), (now.plus, was.plus, "plus"),
                                 (now.emoji, was.emoji, "emoji"), (now.end, was.end, "filled button")] {
                XCTAssertEqual(a.minX, b.minX, accuracy: 0.5, "\(said): the \(name) not moved sideways")
                XCTAssertEqual(a.width, b.width, accuracy: 0.5, "\(said): the \(name) as wide")
            }
            XCTAssertEqual(now.box.maxY, was.box.maxY, accuracy: 0.5, "\(said): the box's foot where it was")
        }
        /// The colour of the screen at `point`, as 0xRRGGBB.
        func hex(_ point: CGPoint) -> UInt32 {
            let seen = colour(at: point)
            return UInt32(seen.red) << 16 | UInt32(seen.green) << 8 | UInt32(seen.blue)
        }
        /// That the screen at `point` is `wanted`, within a step or two of each part.
        func shows(_ wanted: UInt32, at point: CGPoint) -> Bool {
            let seen = hex(point)
            return [16, 8, 0].allSatisfy { abs(Int((seen >> $0) & 0xFF) - Int((wanted >> $0) & 0xFF)) <= 3 }
        }
        /// The box's ground, filled, with no edge: inside it at its top, and on its very edge.
        func filled(_ look: String) async throws {
            let ground: UInt32 = look == "light" ? 0xECECEC : 0x242424
            try await eventually("\(look): the box filled, no edge") {
                let b = box.frame
                return shows(ground, at: CGPoint(x: b.midX, y: b.minY + 4)) && shows(ground, at: CGPoint(x: b.midX, y: b.minY + 0.5))
            }
        }
        /// The card of what is answered at the top of the box, 8 points inside it, on the
        /// conversation's own ground; the words under it, the buttons still at the foot.
        func answering(_ look: String) async throws {
            press(asked, until: element("action-reply"), "\(look): what can be done with the message")
            element("action-reply").tap()
            let drafting = element("drafting")
            XCTAssertTrue(drafting.waitForExistence(timeout: 10), "\(look): the card of what is answered")
            composer.typeText("and an answer")
            composerHolds("and an answer", "\(look): the answer")
            let parts = try await inPlace("\(look): answering")
            let cross = element("draft-cancel").frame
            let said = "\(look): card \(drafting.frame), cross \(cross), box \(parts.box), words \(parts.words)"
            XCTAssertEqual(cross.maxX, parts.box.maxX - 8, accuracy: 1, "\(said): the card 8 inside the box's end")
            XCTAssertEqual(cross.minY, parts.box.minY + 8 + 8, accuracy: 1, "\(said): and 8 under its top")
            XCTAssertEqual(drafting.frame.minX, parts.box.minX + 8 + 16, accuracy: 1, "\(said): its words 16 into the card")
            XCTAssertGreaterThanOrEqual(parts.words.minY, max(drafting.frame.maxY, cross.maxY), "\(said): the words under it")
            let ground: UInt32 = look == "light" ? 0xFFFFFF : 0x000000
            let box: UInt32 = look == "light" ? 0xECECEC : 0x242424
            let level = drafting.frame.midY
            XCTAssertTrue(shows(ground, at: CGPoint(x: drafting.frame.minX - 8, y: level)),
                          "\(said): the card on the conversation's ground, \(String(hex(CGPoint(x: drafting.frame.minX - 8, y: level)), radix: 16))")
            XCTAssertTrue(shows(box, at: CGPoint(x: parts.box.minX + 4, y: level)),
                          "\(said): the box's ground round it, \(String(hex(CGPoint(x: parts.box.minX + 4, y: level)), radix: 16))")
            settle()
            shot("composer-reply-\(look)")
            element("draft-cancel").tap()
            XCTAssertTrue(drafting.waitForNonExistence(timeout: 10), "\(look): the answer given up")
            composer.tap()
            composer.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: 20))
            composerHolds("", "\(look): empty again")
        }

        // Empty: one line high, the microphone in the filled button's place.
        let empty = try await inPlace("empty")
        XCTAssertEqual(empty.box.height, 48, accuracy: 0.5, "the box one line high: \(empty)")
        XCTAssertTrue(app.buttons["record"].exists, "the microphone, with nothing written")
        try await filled("light")

        // A touch in the box beside where its words stand (at its foot, past the plus): the
        // box has the keyboard. (Its words' view is the box's whole height, not a line's.)
        XCTAssertEqual(empty.words.height, empty.box.height, accuracy: 0.5, "the words take a touch over all the box: \(empty)")
        box.coordinate(withNormalizedOffset: .zero).withOffset(CGVector(dx: empty.plus.width + 24, dy: empty.box.height - 4)).tap()
        try await eventually("the box with the keyboard, touched beside its words") {
            composer.value(forKey: "hasKeyboardFocus") as? Bool == true
        }

        // One line: as high, its words in the middle of it, level with the buttons.
        composer.typeText("A line that fits.")
        composerHolds("A line that fits.", "one line")
        let one = try await inPlace("one line")
        XCTAssertEqual(one.box.height, 48, accuracy: 0.5, "one line: the box 48 high: \(one)")
        XCTAssertEqual(one.words.midY, one.box.midY, accuracy: 1, "its words in its middle: \(one)")
        settle()
        shot("composer-one-line-light")

        // Four lines: taller only, the buttons beside the last line.
        composer.typeText("\ntwo\nthree\nfour")
        composerHolds("A line that fits.\ntwo\nthree\nfour", "four lines")
        try await eventually("the box four lines high") { box.frame.height > 48 + 40 }
        let four = try await inPlace("four lines")
        sideways(four, one, "four lines")
        XCTAssertEqual(four.box.height, four.words.height, accuracy: 1, "the words take a touch over all the box: \(four)")
        // Their lines 12 inside it over and under, as a picture of it shows them (dark words
        // on the light box): none in the 10 points at its top and at its foot, the last line
        // over its foot's 12, beside the plus.
        let across = { (y: CGFloat, high: CGFloat) in CGRect(x: four.plus.maxX, y: y, width: four.emoji.minX - four.plus.maxX, height: high) }
        XCTAssertFalse(anyPixel(in: across(four.box.minY + 1, 9)) { $0.dark }, "no words in the box's top 10 points: \(four)")
        XCTAssertFalse(anyPixel(in: across(four.box.maxY - 10, 9)) { $0.dark }, "nor in its foot's: \(four)")
        XCTAssertTrue(anyPixel(in: across(four.box.maxY - 12 - 16, 14)) { $0.dark }, "the last line over its foot's 12: \(four)")
        XCTAssertEqual(four.plus.midY, four.box.maxY - 12 - 12, accuracy: 3, "the plus beside the last line: \(four)")
        settle()
        shot("composer-four-lines-light")

        // Twelve lines: no higher than the box grows, its words scrolling; fourteen the same.
        composer.typeText("\nfive\nsix\nseven\neight\nnine\nten\neleven\ntwelve")
        try await Task.sleep(for: .seconds(1))
        let twelve = try await inPlace("twelve lines")
        sideways(twelve, one, "twelve lines")
        XCTAssertGreaterThan(twelve.box.height, four.box.height + 10, "taller than four lines: \(twelve)")
        composer.typeText("\nthirteen\nfourteen")
        try await Task.sleep(for: .seconds(1))
        let fourteen = try await inPlace("fourteen lines")
        sideways(fourteen, one, "fourteen lines")
        XCTAssertEqual(fourteen.box.height, twelve.box.height, accuracy: 0.5, "no higher than it grows: \(fourteen)")

        // Emptied: one line again, where it was.
        let written = composer.value as? String ?? ""
        composer.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: (written as NSString).length + 2))
        composerHolds("", "emptied")
        let cleared = try await inPlace("emptied")
        sideways(cleared, one, "emptied")
        XCTAssertEqual(cleared.box.height, 48, accuracy: 0.5, "one line high again: \(cleared)")

        // A long line that wraps: the same, taller only.
        let long = "The kiln went up to cone 6 overnight and the cobalt came out a deep even blue, "
            + "with none of the crawling we had on the last batch."
        composer.typeText(long)
        composerHolds(long, "a long line")
        try await eventually("the long line on several lines") { box.frame.height > 48 + 15 }
        let wrapped = try await inPlace("a long line")
        sideways(wrapped, one, "a long line")
        composer.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: (long as NSString).length + 2))
        composerHolds("", "emptied again")

        try await answering("light")

        // By night and in black: the same box on the dark grey, and its pictures.
        for look in ["dark", "black"] {
            startAgain(in: look)
            tap(app.buttons["room \(room)"], until: composer, "\(look): the conversation")
            try await filled(look)
            composer.tap()
            composer.typeText("A line that fits.")
            composerHolds("A line that fits.", "\(look): one line")
            let one = try await inPlace("\(look): one line")
            settle()
            shot("composer-one-line-\(look)")
            composer.typeText("\ntwo\nthree\nfour")
            composerHolds("A line that fits.\ntwo\nthree\nfour", "\(look): four lines")
            try await eventually("\(look): the box four lines high") { box.frame.height > 48 + 40 }
            let four = try await inPlace("\(look): four lines")
            sideways(four, one, "\(look): four lines")
            settle()
            shot("composer-four-lines-\(look)")
            composer.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: 40))
            composerHolds("", "\(look): empty")
            try await answering(look)
        }
    }

    /// While the people that fit a name being written are offered, the box keeps what is
    /// being written in sight, also with an answer's card in it and the keyboard up: over the
    /// keyboard, at least a line high with the cursor in it, and all its lines where the offers
    /// keep one and a half of theirs, which give way first and scroll; the offers under the bar
    /// over the conversation. (Five of them took all the room there was, the box was pressed
    /// to a few points and pushed under the keyboard, and the first offer under the bar.) As on
    /// Android.
    func testTheWordsStayInSightWhileNamesAreOffered() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "cas\(run)"
        let mine = try await lab.register(me, "cas-secret-1", signedIn: true)
        // Five who all fit "@potter", as many as are offered.
        var potters: [Someone] = []
        for letter in ["a", "b", "c", "d", "e"] {
            potters.append(try await lab.register("potter\(letter)\(run)", "potter-secret-1", signedIn: true))
        }
        let room = "Plans \(run)"
        let roomId = try await potters[0].createRoom(named: room, invite: [mine.userId] + potters.dropFirst().map(\.userId))
        for other in potters.dropFirst() { try await other.join(roomId) }
        let said = "The kiln cooled overnight"
        try await potters[0].send(said, to: roomId)
        signIn(lab, me, "cas-secret-1")
        accept(room, saying: said)
        let composer = element("composer")
        let box = element("composer-box")
        let drafting = element("drafting")
        press(message(said), until: element("action-reply"), "what can be done with the message")
        element("action-reply").tap()
        XCTAssertTrue(drafting.waitForExistence(timeout: 10), "the card of what is answered")
        // Three short lines and a fourth with the name being written, the cursor at its end.
        composer.typeText("So\nit\nis\n@potter")
        composerHolds("So\nit\nis\n@potter", "four lines, a name being written")
        let offers = app.buttons.matching(NSPredicate(format: "identifier BEGINSWITH 'person potter'"))
        try await eventually("the five offered") { offers.count == 5 }
        settle()
        let keyboard = app.keyboards.firstMatch
        XCTAssertTrue(keyboard.exists, "the keyboard up")
        let words = composer.frame
        let foot = keyboard.frame.minY
        let top = app.buttons["room-title"].frame.maxY
        let rows = (0..<offers.count).map { offers.element(boundBy: $0).frame }
        let state = "box \(box.frame), words \(words), card \(drafting.frame), keyboard from \(foot), bar to \(top), offers \(rows)"
        shot("mention-offers-answer")

        // The line being written: the box over the keyboard, at least a line high, the cursor in it.
        XCTAssertLessThanOrEqual(box.frame.maxY, foot + 1, "\(state): the box over the keyboard")
        XCTAssertGreaterThanOrEqual(words.height, 48 - 0.5, "\(state): the box at least a line high")
        var caret: CGRect?
        let until = Date().addingTimeInterval(4)
        while caret == nil, Date() < until {
            caret = cursor(in: words.insetBy(dx: 0, dy: 2))
            if caret == nil { Thread.sleep(forTimeInterval: 0.15) }
        }
        XCTAssertNotNil(caret, "\(state): the cursor in sight in the box")
        // The card over the words; the offers between the bar and the box, the first of them
        // whole, and at least one and a half rows of them in sight.
        XCTAssertLessThanOrEqual(drafting.frame.maxY, words.minY + 1, "\(state): the card over the words")
        XCTAssertGreaterThanOrEqual(rows[0].minY, top - 1, "\(state): the first offer under the bar")
        XCTAssertLessThanOrEqual(rows[0].maxY, box.frame.minY + 1, "\(state): the first offer over the box")
        let inSight = rows.map { max(0, min($0.maxY, box.frame.minY) - max($0.minY, top)) }.reduce(0, +)
        XCTAssertGreaterThanOrEqual(inSight, 1.5 * rows[0].height - 1, "\(state): one and a half offers in sight")

        // A name chosen: the offers go, and the box is as high as it was while they were
        // there: all its lines were in sight.
        app.buttons["person pottera\(run)"].tap()
        try await eventually("the offers gone") { offers.count == 0 }
        composerHolds("So\nit\nis\n@potter" + "a\(run) ", "the name chosen")
        settle()
        XCTAssertEqual(composer.frame.height, words.height, accuracy: 1, "\(state): all the box's lines in sight with the offers, as without: \(composer.frame)")
    }

    /// Where an answer's card has no room in the box, an iPhone on its side with the keyboard
    /// up and the answer a few lines long, the card goes, whole (`CardOverWords`,
    /// ComposerRow.swift): to VoiceOver as well, its words and its cross, which it still read
    /// while nothing of them was shown. With room again, the device upright, the card is
    /// there again, shown and read. (Begun upright: on its side, with the keyboard up, there
    /// is no room for the card even beside one line.)
    func testACardWithoutRoomIsNotReadEither() async throws {
        try XCTSkipUnless(UIDevice.current.userInterfaceIdiom == .phone, "an iPhone on its side")
        let lab = try Lab()
        let run = Lab.run
        let me = "ines\(run)"
        let mine = try await lab.register(me, "ines-secret-1", signedIn: true)
        let ted = try await lab.register("ted\(run)", "ted-secret-1", signedIn: true)
        let room = "Kiln \(run)"
        let roomId = try await ted.createRoom(named: room, invite: [mine.userId])
        // Long enough for two lines on the card.
        let said = "Who fires the kiln tonight, and who stays to unload it in the morning before the class comes in?"
        try await ted.send(said, to: roomId)
        signIn(lab, me, "ines-secret-1")
        accept(room, saying: said)
        let composer = element("composer")
        let drafting = element("drafting")
        let cross = element("draft-cancel")
        press(message(said), until: element("action-reply"), "what can be done with the message")
        element("action-reply").tap()
        XCTAssertTrue(drafting.waitForExistence(timeout: 10), "the card of what is answered")
        XCTAssertTrue(cross.exists, "the card's cross")
        let written = "I do\nat nine\nwith cones\nand a mask\nand gloves"
        composer.typeText(written)
        composerHolds(written, "five lines")
        XCTAssertGreaterThan(drafting.frame.height, 10, "the card shown upright: \(drafting.frame)")

        // On its side, with the keyboard up.
        addTeardownBlock { MainActor.assumeIsolated { XCUIDevice.shared.orientation = .portrait } }
        XCUIDevice.shared.orientation = .landscapeLeft
        let window = app.windows.firstMatch
        try await eventually("the device on its side") { window.frame.width > window.frame.height }
        settle()
        let keyboard = app.keyboards.firstMatch
        XCTAssertTrue(keyboard.exists, "the keyboard up")
        // (The card's frame only where it is there to ask: asked of what is not, the test stops.)
        let card = drafting.exists ? "\(drafting.frame)" : "none"
        let state = "box \(element("composer-box").frame), words \(composer.frame), card \(card), keyboard \(keyboard.frame)"
        shot("composer-card-without-room")

        // No room for the card: not shown, and not read out either.
        XCTAssertTrue(drafting.waitForNonExistence(timeout: 10), "\(state): the card's words, out of VoiceOver's reach")
        XCTAssertFalse(cross.exists, "\(state): the card's cross, as well: \(cross.exists ? "\(cross.frame)" : "")")
        XCTAssertGreaterThanOrEqual(composer.frame.height, 48 - 0.5, "\(state): the box's line with the cursor, kept")

        // Upright, with room for it: there again, to see and to VoiceOver.
        XCUIDevice.shared.orientation = .portrait
        try await eventually("the device upright") { window.frame.width < window.frame.height }
        XCTAssertTrue(drafting.waitForExistence(timeout: 10), "the card's words, there again")
        XCTAssertTrue(cross.exists, "the card's cross, there again")
        XCTAssertGreaterThan(drafting.frame.height, 10, "the card shown: \(drafting.frame)")
        shot("composer-card-with-room")
    }

    /// The line being written stays in view once the box stops growing and its words scroll
    /// (from the seventh line on): after each return, as a long line wraps on, and after a
    /// paste, at the usual size of text and at a large one, with the keyboard up. In view is
    /// inside the room its words are drawn in, 12 under the box's top and over its foot: the
    /// cursor (in the theme's colour, the words being black) whole, as high as on one line,
    /// on the last line. A hand that scrolls the words back up is not pulled back down;
    /// writing on brings the cursor into view again. (As a long message wrapped on, from the
    /// seventh line, the line being written stood under the room at the box's foot, only the
    /// top of its letters showing: a report from a tester, December 2026.)
    func testTheLineBeingWrittenStaysInViewOnceTheBoxScrolls() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "rhea\(run)"
        let mine = try await lab.register(me, "rhea-secret-1", signedIn: true)
        let tom = try await lab.register("tom\(run)", "tom-secret-1", signedIn: true)
        let room = "Long notes \(run)"
        let roomId = try await tom.createRoom(named: room, invite: [mine.userId])
        try await tom.send("send me the whole firing log", to: roomId)

        signIn(lab, me, "rhea-secret-1")
        accept(room, saying: "send me the whole firing log")
        let composer = element("composer")

        /// Where the words are drawn in the box's view: 12 under its top and over its foot
        /// (once it is more than a line high), short of its scroll bar; and how high a line is,
        /// six of them filling it once it stops growing.
        func drawn() -> (area: CGRect, line: CGFloat) {
            let words = composer.frame
            let area = CGRect(x: words.minX + 1, y: words.minY + 12, width: words.width - 10, height: words.height - 24)
            return (area, area.height / 6)
        }
        /// The cursor as it is drawn in `area` at its tallest, as it blinks, in the pictures of
        /// the screen of a few seconds (or until it is `enough` high).
        func tallestCursor(in area: CGRect, seconds: TimeInterval, enough: CGFloat = .infinity) -> CGRect? {
            var seen: CGRect?
            let until = Date().addingTimeInterval(seconds)
            repeat {
                if let now = cursor(in: area), now.height > (seen?.height ?? 0) { seen = now }
                if let seen, seen.height >= enough { break }
                Thread.sleep(forTimeInterval: 0.15)
            } while Date() < until
            return seen
        }
        /// How high the cursor is drawn whole: on the one line of a box that does not scroll,
        /// where nothing cuts it off.
        var whole: CGFloat = 0
        func measureTheCursor(_ what: String) {
            whole = tallestCursor(in: composer.frame, seconds: 2)?.height ?? 0
            XCTAssertGreaterThan(whole, 10, "\(what): the cursor, on one line")
        }
        /// That the cursor stands whole in the room the words are drawn in (as high as on one
        /// line: not cut off where that room ends), on its last line.
        func cursorInView(_ what: String, file: StaticString = #filePath, line: UInt = #line) {
            let (area, high) = drawn()
            let seen = tallestCursor(in: area, seconds: 4, enough: whole - 1)
            let said = "\(what): cursor \(String(describing: seen)) in \(area), \(whole) high whole, lines \(high) high"
            if seen.map({ $0.height < whole - 1 || $0.maxY < area.maxY - high - 2 }) ?? true { shot("composer-caret-lost-\(what)") }
            guard let seen else { return XCTFail("\(said): the cursor in view", file: file, line: line) }
            XCTAssertGreaterThanOrEqual(seen.height, whole - 1, "\(said): the cursor whole, not cut off at an edge", file: file, line: line)
            XCTAssertGreaterThanOrEqual(seen.maxY, area.maxY - high - 2, "\(said): on the last line", file: file, line: line)
        }
        /// Empties the box.
        func empty(_ what: String) {
            let written = composer.value as? String ?? ""
            if !written.isEmpty {
                composer.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: (written as NSString).length + 2))
            }
            composerHolds("", "\(what): empty")
        }
        /// A line typed, a return at a time, to eleven, then "end": the cursor in view on each
        /// from the seventh, and at the end the last line where the first stood (the lines
        /// between are empty: only the first and the last have ink).
        func returns(_ what: String) async throws {
            composer.typeText("top")
            measureTheCursor(what)
            for number in 2...11 {
                composer.typeText("\n")
                if number >= 7 { cursorInView("\(what), line \(number)") }
            }
            composer.typeText("end")
            composerHolds("top" + String(repeating: "\n", count: 10) + "end", "\(what): eleven lines")
            cursorInView("\(what), end")
            let (area, high) = drawn()
            let first = CGRect(x: area.minX, y: area.minY + 2, width: area.width, height: high - 4)
            let last = CGRect(x: area.minX, y: area.maxY - high + 2, width: area.width, height: high - 4)
            XCTAssertTrue(anyPixel(in: last) { $0.dark }, "\(what): \"end\" on the box's last line")
            XCTAssertFalse(anyPixel(in: first) { $0.dark }, "\(what): \"top\" scrolled away over the first")
            shot("composer-caret-returns-\(what)")
            // Scrolled back up by hand: it stays there, "top" in view.
            composer.swipeDown()
            try await eventually("\(what): scrolled back up by hand, \"top\" in view", seconds: 10) {
                anyPixel(in: first) { $0.dark }
            }
            Thread.sleep(forTimeInterval: 1.5)
            XCTAssertTrue(anyPixel(in: first) { $0.dark }, "\(what): still up, as the hand left it")
            // Written on: the cursor in view again.
            composer.typeText("!")
            cursorInView("\(what), written on after scrolling up")
            empty(what)
        }
        /// A long line that wraps over more lines than the box holds, typed on: the cursor in
        /// view as it goes on.
        func wraps(_ what: String) {
            let sentence = "The kiln went up to cone 6 overnight and the cobalt came out a deep even blue, "
                + "with none of the crawling we had on the last batch. "
            for round in 1...4 {
                composer.typeText(sentence)
                if round >= 3 { cursorInView("\(what), wrapped \(round)") }
            }
            composerHolds(String(repeating: sentence, count: 4), "\(what): the long line")
            shot("composer-caret-wraps-\(what)")
            empty(what)
        }

        composer.tap()
        try await returns("usual")
        wraps("usual")
        // Pasted: twelve lines at once, the cursor after the last, in view.
        let pasted = (1...12).map { "pasted line \($0)" }.joined(separator: "\n")
        UIPasteboard.general.string = pasted
        paste()
        composerHolds(pasted, "pasted")
        cursorInView("pasted")
        empty("pasted")

        // At a large size of text (Settings, Accessibility, Larger Text), the same.
        app.terminate()
        app.launchArguments = app.launchArguments.filter { $0 != "--forget-everything" }
            + ["-UIPreferredContentSizeCategoryName", "UICTContentSizeCategoryAccessibilityL"]
        app.launch()
        let row = app.buttons["room \(room)"]
        try await eventually("the conversation, or the list", seconds: 60) { composer.exists || row.exists }
        if !composer.exists { tap(row, until: composer, "the conversation of \(room)") }
        composer.tap()
        try await eventually("the box with the keyboard") { composer.value(forKey: "hasKeyboardFocus") as? Bool == true }
        empty("large")
        try await returns("large")
        wraps("large")
    }

    /// Where the cursor is drawn in `rect`, in points from the screen's top left: the
    /// tallest upright stroke in a colour (the theme's), not the black and greys of the words
    /// and the box, nor a spelling mark under a word (which lies flat); nil where there is
    /// none. From one picture of the screen.
    private func cursor(in rect: CGRect) -> CGRect? {
        guard let image = XCUIScreen.main.screenshot().image.cgImage else { return nil }
        let scale = CGFloat(image.width) / app.windows.firstMatch.frame.width
        let cut = CGRect(x: rect.minX * scale, y: rect.minY * scale, width: rect.width * scale, height: rect.height * scale).integral
        guard let part = image.cropping(to: cut) else { return nil }
        let (width, height) = (part.width, part.height)
        var bytes = [UInt8](repeating: 0, count: width * height * 4)
        let drawn: Bool = bytes.withUnsafeMutableBytes { buffer in
            guard let context = CGContext(data: buffer.baseAddress, width: width, height: height, bitsPerComponent: 8,
                                          bytesPerRow: width * 4, space: CGColorSpaceCreateDeviceRGB(),
                                          bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue) else { return false }
            context.draw(part, in: CGRect(x: 0, y: 0, width: width, height: height))
            return true
        }
        guard drawn else { return nil }
        let inColour = { (x: Int, y: Int) -> Bool in
            let at = (y * width + x) * 4
            let (red, green, blue) = (Int(bytes[at]), Int(bytes[at + 1]), Int(bytes[at + 2]))
            return max(red, green, blue) - min(red, green, blue) > 60
        }
        // (The longest run down a column of pixels, of any column.)
        var tallest: (x: Int, top: Int, length: Int)?
        for x in 0..<width {
            var top = 0, length = 0
            for y in 0...height {
                if y < height, inColour(x, y) {
                    if length == 0 { top = y }
                    length += 1
                } else {
                    if length > (tallest?.length ?? 0) { tallest = (x, top, length) }
                    length = 0
                }
            }
        }
        guard let tallest else { return nil }
        return CGRect(x: (cut.minX + CGFloat(tallest.x)) / scale, y: (cut.minY + CGFloat(tallest.top)) / scale,
                      width: 1 / scale, height: CGFloat(tallest.length) / scale)
    }

    /// Pastes what is on the pasteboard into the box, from iOS's menu.
    private func paste() {
        let composer = element("composer")
        composer.tap()
        let paste = app.menuItems["Paste"]
        for _ in 0..<4 where !paste.exists {
            composer.tap()
            _ = paste.waitForExistence(timeout: 3)
        }
        XCTAssertTrue(paste.exists, "Paste, in iOS's menu")
        paste.tap()
        allowPasting()
    }

    /// iOS asks before an app reads what another app copied, where it does: allowed.
    private func allowPasting() {
        let system = XCUIApplication(bundleIdentifier: "com.apple.springboard")
        for place in [app!, system] {
            let allow = place.buttons["Allow Paste"]
            if allow.waitForExistence(timeout: 2) {
                allow.tap()
                return
            }
        }
    }

    /// Selects the first word in the box: two touches on it, as a hand would.
    private func selectFirstWord(of composer: XCUIElement) {
        // (The first line 12 under the top of the words' view, at least.)
        composer.coordinate(withNormalizedOffset: .zero).withOffset(CGVector(dx: 18, dy: 12 + 10)).doubleTap()
    }

    /// Selects all that is in the box, two lines of it, from the menu iOS shows at the
    /// cursor: a touch at the far end of the last line puts the cursor there, and a second
    /// touch on it, a moment later, brings the menu. (The menu for a word that is selected
    /// has no "Select All": Cut, Copy, Paste, Replace….)
    private func selectAll(of composer: XCUIElement) {
        let end = composer.coordinate(withNormalizedOffset: CGVector(dx: 0.97, dy: 0.75))
        end.tap()
        Thread.sleep(forTimeInterval: 0.8)
        let all = app.menuItems["Select All"]
        for _ in 0..<3 where !all.exists {
            end.tap()
            _ = all.waitForExistence(timeout: 3)
        }
        XCTAssertTrue(all.exists, "Select All, in iOS's menu: \(app.menuItems.allElementsBoundByIndex.map(\.label))")
        all.tap()
    }

    /// What the core says itself is in the app's language too (crates/smaltino-core/src/words.rs):
    /// in Dutch, what a place shared as it changes is in the list of rooms, and why a command
    /// cannot be done. As on Android and the web.
    func testTheCoresOwnWordsAreInTheLanguageOfTheApp() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "ann\(run)"
        let ann = try await lab.register(me, "ann-secret-1", signedIn: true)
        let ben = try await lab.register("ben\(run)", "ben-secret-1", signedIn: true)
        let room = "Walk \(run)"
        let walk = try await ben.createRoom(named: room, invite: [ann.userId])
        try await ann.join(walk)
        // Ben shares where he is there, as it changes.
        try await ben.setState("org.matrix.msc3672.beacon_info", key: ben.userId, [
            "live": true,
            "org.matrix.msc3488.ts": Int(Date().timeIntervalSince1970 * 1000),
            "timeout": 3_600_000,
            "org.matrix.msc3488.asset": ["type": "m.self"],
        ], in: walk)

        app.launchArguments += ["-AppleLanguages", "(nl)"]
        signIn(lab, me, "ann-secret-1")
        // In the list: what the latest there is, in Dutch.
        XCTAssertTrue(showing("[Live locatie]").waitForExistence(timeout: 60), "the share in the list, in Dutch")
        XCTAssertFalse(showing("[Live location]").exists, "not in English")
        shot("core-words-list-nl")

        // A command that is not known: why it is not sent, in Dutch.
        touch(app.buttons["room \(room)"], until: element("composer"), "the conversation")
        let composer = element("composer")
        composer.tap()
        composer.typeText("/frobnicate de oven")
        app.buttons["send"].tap()
        XCTAssertTrue(showing("/frobnicate is hier geen opdracht").waitForExistence(timeout: 30), "why it was not sent, in Dutch")
        XCTAssertFalse(showing("is not a command here").exists, "not in English")
        shot("core-words-refused-nl")
    }
}

/// The formatted form of a message, as it was sent; empty for one without.
private func formattedBody(_ event: [String: Any]) -> String {
    (event["content"] as? [String: Any])?["formatted_body"] as? String ?? ""
}

/// A photo as a device's camera writes it: HEIC, lying on its side with a note that says to
/// turn it a quarter (64 by 48, to be shown 48 by 64), and a note of where it was taken.
@MainActor private func sidewaysHeic() -> Data? {
    let format = UIGraphicsImageRendererFormat()
    format.scale = 1
    let drawn = UIGraphicsImageRenderer(size: CGSize(width: 64, height: 48), format: format).image { context in
        UIColor(red: 60 / 255, green: 140 / 255, blue: 40 / 255, alpha: 1).setFill()
        context.fill(CGRect(x: 0, y: 0, width: 64, height: 48))
    }
    let out = NSMutableData()
    guard let pixels = drawn.cgImage,
          let destination = CGImageDestinationCreateWithData(out, UTType.heic.identifier as CFString, 1, nil) else { return nil }
    let notes: [CFString: Any] = [
        // 6: the picture is to be turned a quarter clockwise to stand upright.
        kCGImagePropertyOrientation: 6,
        kCGImagePropertyGPSDictionary: [
            kCGImagePropertyGPSLatitude: 52.09, kCGImagePropertyGPSLatitudeRef: "N",
            kCGImagePropertyGPSLongitude: 5.12, kCGImagePropertyGPSLongitudeRef: "E",
        ],
    ]
    CGImageDestinationAddImage(destination, pixels, notes as CFDictionary)
    guard CGImageDestinationFinalize(destination) else { return nil }
    // (Only where the note of the place went in does its absence at the other side say anything.)
    let written = CGImageSourceCreateWithData(out, nil).flatMap { CGImageSourceCopyPropertiesAtIndex($0, 0, nil) as? [CFString: Any] }
    guard written?[kCGImagePropertyGPSDictionary] != nil else { return nil }
    return out as Data
}
