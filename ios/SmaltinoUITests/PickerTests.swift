import CoreText
import UIKit
import XCTest

extension RoomTest {
    /// Ask Files where to save the real export. Cancel before writing anything to a provider.
    func cancelPackSave(_ id: String, shot name: String) {
        let export = element(id)
        XCTAssertTrue(export.waitForExistence(timeout: 30))
        XCTAssertTrue(export.label.contains("Save as ZIP"), export.label)
        export.tap()
        let save = app.buttons.matching(NSPredicate(format: "label IN {'Save', 'Move'}")).firstMatch
        guard save.waitForExistence(timeout: 60) else { return XCTFail("the Files save sheet") }
        let filename = app.descendants(matching: .any).matching(NSPredicate(
            format: "label IN {'emoji', 'emoji.zip'} OR value IN {'emoji', 'emoji.zip'} OR label CONTAINS 'emoji.zip'"
        )).firstMatch
        XCTAssertTrue(filename.waitForExistence(timeout: 10), "a neutral filename, with the extension possibly hidden")
        shot(name)
        app.buttons["Cancel"].firstMatch.tap()
        XCTAssertTrue(save.waitForNonExistence(timeout: 20), "the sheet dismissed")
        XCTAssertTrue(export.waitForExistence(timeout: 20))
        XCTAssertTrue(export.isEnabled, "ready again after cancellation")
    }
}

/// Whether the device's emoji font draws `symbol` as one picture, as the app's picker asks.
private func drawnAsOne(_ symbol: String) -> Bool {
    let font = CTFontCreateWithName("AppleColorEmoji" as CFString, 20, nil)
    let written = NSAttributedString(string: symbol, attributes: [NSAttributedString.Key(kCTFontAttributeName as String): font])
    let runs = CTLineGetGlyphRuns(CTLineCreateWithAttributedString(written)) as? [CTRun] ?? []
    guard runs.count == 1, CTRunGetGlyphCount(runs[0]) == 1 else { return false }
    let used = (CTRunGetAttributes(runs[0]) as NSDictionary)[kCTFontAttributeName as String]
    guard let used, CFGetTypeID(used as CFTypeRef) == CTFontGetTypeID() else { return true }
    return (CTFontCopyPostScriptName(used as! CTFont) as String) != "LastResort"
}

/// The picker: every emoji there is, the room's own, stickers and GIFs; for a reaction and
/// for what is being written. The other side acts through the API, and what the app sent
/// is looked for there.
final class PickerTests: RoomTest {
    /// What stands before a picture is chosen for a pack.
    private func checkPackNotice(_ id: String) {
        let notice = element(id)
        XCTAssertTrue(notice.waitForExistence(timeout: 10), "the notice before a picture is chosen")
        XCTAssertEqual(notice.label, "Pack pictures are not encrypted. The server can see them.")
        XCTAssertTrue(app.windows.firstMatch.frame.contains(notice.frame), "the notice in sight")
    }

    /// Every emoji to pick from, by group or by name, for a reaction and in the box; those
    /// picked most often first, kept with the account for all its devices.
    func testAllEmojiForAReactionAndInTheBoxAndThosePickedMostOften() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "pia\(run)"
        // (Signed in here too: a device of Pia's beside the app, for what the account keeps.)
        let mine = try await lab.register(me, "pia-secret-1", signedIn: true)
        let quin = try await lab.register("quin\(run)", "quin-secret-1", signedIn: true)
        // Picked on another device before: the account keeps it, and the app offers it first.
        try await mine.setAccountData("io.element.recent_emoji", ["recent_emoji": [["🦊", 2]]])
        let room = "Glazes \(run)"
        let roomId = try await quin.createRoom(named: room, invite: [mine.userId])
        let celadon = try await quin.send("the celadon came out well", to: roomId)

        signIn(lab, me, "pia-secret-1")
        accept(room, saying: "the celadon came out well")

        // A reaction: after the six that are one touch away, the way to all the others.
        press(message("the celadon came out well"), until: element("react-more"), "the way to more reactions")
        tap(element("react-more"), until: element("emoji-search"), "every emoji, to pick from")
        XCTAssertTrue(app.buttons["grinning face"].waitForExistence(timeout: 30), "the emoji, group after group")
        try await eventually("the fox that another device picked, first among those picked most often") {
            app.staticTexts["Picked most often"].exists && firstEmoji() == "fox"
        }
        shot("emoji-for-a-reaction")
        // The list is Emoji 18's: an emoji of 2025 is offered where the device draws it, and
        // left out where its font would show an empty box (the app asks Core Text the same).
        write("distorted face", in: "emoji-search")
        if drawnAsOne("🫪") {
            XCTAssertTrue(app.buttons["distorted face"].waitForExistence(timeout: 30), "an emoji of Emoji 17, which this device draws")
        } else {
            XCTAssertFalse(app.buttons["distorted face"].waitForExistence(timeout: 3), "no emoji this device cannot draw")
        }
        element("emoji-search").typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: "distorted face".count))
        // By name.
        write("rocket", in: "emoji-search")
        let rocket = app.buttons["rocket"]
        XCTAssertTrue(rocket.waitForExistence(timeout: 30), "what the search found")
        XCTAssertFalse(app.buttons["grinning face"].exists, "and nothing else")
        shot("emoji-found")
        // The search's cross empties it and keeps the keyboard: every emoji again.
        let search = element("emoji-search")
        let clear = app.buttons["emoji-search-clear"]
        XCTAssertTrue(clear.exists, "the cross that empties the search")
        clear.tap()
        XCTAssertTrue(app.staticTexts["Picked most often"].waitForExistence(timeout: 30), "every emoji again, those picked most often first")
        XCTAssertFalse(clear.exists, "no cross while the search is empty")
        XCTAssertEqual(search.value(forKey: "hasKeyboardFocus") as? Bool, true, "the keyboard kept")
        search.typeText("rocket")
        XCTAssertTrue(rocket.waitForExistence(timeout: 30), "what the search found again")
        rocket.tap()
        XCTAssertTrue(reaction("🚀 1").waitForExistence(timeout: 30), "the reaction under the message")
        try await eventually("the rocket at Quin") {
            try await quin.events(in: roomId).contains {
                pickerAnnotation($0) == "\(celadon) 🚀" && $0["sender"] as? String == mine.userId &&
                    ($0["content"] as? [String: Any])?["com.beeper.reaction.shortcode"] == nil
            }
        }
        try await eventually("the rocket kept with the account, before the fox: the latest first, each counted") {
            let kept = await mine.accountData("io.element.recent_emoji")?["recent_emoji"] as? [[Any]] ?? []
            return kept.map { "\($0.first ?? "") \($0.last ?? "")" } == ["🚀 1", "🦊 2"]
        }

        // In the box: an emoji goes where the cursor stands, and the picker stays for more.
        let composer = element("composer")
        composer.tap()
        composer.typeText("tea")
        composerCursor(toEnd: false)
        tap(element("emoji-button"), until: element("tab-Emoji"), "the picker under the box")
        XCTAssertTrue(app.buttons["grinning face"].waitForExistence(timeout: 30), "the emoji, on the first tab")
        // It stands under the box, in the keyboard's place, and the box stays in sight above it.
        XCTAssertLessThanOrEqual(composer.frame.maxY, element("tab-Emoji").frame.minY + 1, "the box above the picker")
        XCTAssertEqual(app.keyboards.count, 0, "no keyboard with the picker")
        // Offered by how often: the fox, picked twice, first; the rocket, picked once just now,
        // after it.
        try await eventually("the fox picked twice first, then the rocket picked just now") {
            emojiOffered(2) == ["fox", "rocket"]
        }
        shot("emoji-in-the-box")
        app.buttons["grinning face"].firstMatch.tap()
        app.buttons["grinning face"].firstMatch.tap()
        composerHolds("😀😀tea", "both before what was written")
        // By group: a sign for each, which goes to it.
        let food = app.buttons.matching(NSPredicate(format: "identifier == 'emoji-group' AND label == 'Food & Drink'")).firstMatch
        XCTAssertTrue(food.waitForExistence(timeout: 10), "a sign for each group")
        tap(food, until: app.buttons["grapes"], "the group gone to")
        app.buttons["grapes"].tap()
        composerHolds("😀😀🍇tea", "the grapes in the box")
        chosen(food, "the sign of the group that is looked at, marked")
        shot("emoji-by-group")
        // By name: the search takes the keyboard, and the picker stays for what it finds.
        write("teapot", in: "emoji-search")
        let teapot = app.buttons["teapot"]
        XCTAssertTrue(teapot.waitForExistence(timeout: 30), "the teapot, found")
        XCTAssertTrue(element("tab-Emoji").exists, "the picker stays with the keyboard")
        shot("emoji-by-name")
        teapot.tap()
        composerHolds("😀😀🍇🫖tea", "the teapot in the box")
        // A touch on the box brings the keyboard for it, which puts the picker away.
        composer.tap()
        XCTAssertTrue(element("tab-Emoji").waitForNonExistence(timeout: 10), "the picker gone for the keyboard")
        app.buttons["send"].tap()
        XCTAssertTrue(message("😀😀🍇🫖tea").waitForExistence(timeout: 30), "the message here")
        try await eventually("the message at Quin") {
            try await quin.messages(in: roomId).contains("😀😀🍇🫖tea")
        }
    }

    /// A picture in the room's pack is an emoji of the room's own: offered first among the
    /// emoji, written as its name, drawn as its picture in the message, and reacted with.
    /// And one of one's own is added from the emoji: a picture, the name it is written by,
    /// for oneself in every room or for everyone in the room.
    func testTheRoomsOwnEmojiAndOneOfOnesOwn() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "rhea\(run)"
        let mine = try await lab.register(me, "rhea-secret-1", signedIn: true)
        let sol = try await lab.register("sol\(run)", "sol-secret-1", signedIn: true)
        let room = "Kiln log \(run)"
        let roomId = try await sol.createRoom(named: room, invite: [mine.userId])
        // Sol, whose room it is, puts a picture in its pack: an emoji, of one loud colour.
        let blob = try await sol.uploadMedia(pngOf(.magenta, width: 32, height: 32), mime: "image/png", named: "blobcat.png")
        try await sol.setState("im.ponies.room_emotes", [
            "pack": ["display_name": "Kiln pack"],
            "images": ["blobcat": ["url": blob, "usage": ["emoticon"], "info": ["w": 32, "h": 32, "mimetype": "image/png"]]],
        ], in: roomId)
        try await sol.send("what came out of the kiln?", to: roomId)

        signIn(lab, me, "rhea-secret-1")
        accept(room, saying: "what came out of the kiln?")

        // Offered first among the emoji, under its pack's name; picked, its name is written.
        let composer = element("composer")
        tap(element("emoji-button"), until: element("tab-Emoji"), "the picker under the box")
        let blobcat = app.buttons[":blobcat:"]
        XCTAssertTrue(blobcat.waitForExistence(timeout: 30), "the room's own emoji")
        XCTAssertTrue(app.staticTexts["Kiln pack"].exists, "under the name of its pack")
        XCTAssertFalse(element("emoji-pack-notice").exists, "an emoji that is picked is not uploaded")
        XCTAssertLessThan(blobcat.frame.minY, app.buttons["grinning face"].frame.minY, "before Unicode's")
        shot("own-emoji-offered")
        blobcat.tap()
        composerHolds(":blobcat:", "its name in the box")
        composerCursor(toEnd: true)
        composer.typeText(" fresh glaze")
        composerHolds(":blobcat: fresh glaze", "written behind it")
        app.buttons["send"].tap()
        // Sent as the picture, and drawn as the picture here.
        var sentId = ""
        try await eventually("the picture at Sol") {
            guard let sent = try await sol.events(in: roomId).first(where: {
                (($0["content"] as? [String: Any])?["body"] as? String) == ":blobcat: fresh glaze"
            }) else { return false }
            sentId = sent["event_id"] as! String
            let formatted = (sent["content"] as? [String: Any])?["formatted_body"] as? String ?? ""
            XCTAssertTrue(formatted.contains(blob) && formatted.contains("data-mx-emoticon"), formatted)
            return true
        }
        let said = message("fresh glaze")
        XCTAssertTrue(said.waitForExistence(timeout: 30), "the message here")
        try await eventually("its picture among the words") { self.showsColour(.magenta, in: said.frame) }
        XCTAssertTrue(said.label.contains(":blobcat:"), "read out as its name: \(said.label)")
        shot("own-emoji-in-a-message")

        // Reacted with: among every emoji there is, the room's own first.
        press(said, until: element("react-more"), "the way to more reactions")
        tap(element("react-more"), until: app.buttons[":blobcat:"], "the room's own emoji among the reactions")
        app.buttons[":blobcat:"].tap()
        let given = app.buttons.matching(NSPredicate(format: "identifier == 'reaction' AND label == '1'")).firstMatch
        XCTAssertTrue(given.waitForExistence(timeout: 30), "the reaction, as its picture")
        try await eventually("the picture on the reaction") { self.showsColour(.magenta, in: given.frame) }
        try await eventually("the reaction at Sol, by the picture's address") {
            try await sol.events(in: roomId).contains {
                pickerAnnotation($0) == "\(sentId) \(blob)" && $0["sender"] as? String == mine.userId &&
                    ($0["content"] as? [String: Any])?["com.beeper.reaction.shortcode"] as? String == ":blobcat:"
            }
        }
        shot("own-emoji-reaction")

        // An emoji of one's own, added from the emoji: a picture from the library, a name to
        // write it by; for oneself, in every room, as an emoji only.
        tap(element("emoji-button"), until: element("add-emoji"), "the way to add one")
        tap(element("add-emoji"), until: element("emoji-picture-pick"), "the question")
        XCTAssertFalse(app.buttons["emoji-add"].isEnabled, "nothing to add yet")
        XCTAssertFalse(app.buttons["emoji-room"].isEnabled, "the room's pack is Sol's to change")
        XCTAssertFalse(element("emoji-zip-pick").exists, "only those who may change the room's pack can import a ZIP")
        checkPackNotice("emoji-pack-notice")
        XCTAssertLessThanOrEqual(element("emoji-pack-notice").frame.maxY, element("emoji-picture-pick").frame.minY, "above the picture to choose")
        chooseLibraryPhoto(after: element("emoji-picture-pick"))
        try await eventually("the picture, named") { self.element("emoji-picture-pick").label.hasPrefix("IMG_") }
        write("Glaze Kiln", in: "emoji-name")
        XCTAssertTrue(showing("Written as :glaze_kiln:").waitForExistence(timeout: 10), "how it is written")
        shot("add-emoji")
        app.buttons["emoji-add"].tap()
        let added = app.buttons[":glaze_kiln:"]
        XCTAssertTrue(added.waitForExistence(timeout: 60), "the emoji among those offered")
        try await eventually("kept in a room of one's own, as an emoji only") {
            let kept = await mine.ownPacks()
            let image = (kept.first?["images"] as? [String: Any])?["glaze_kiln"] as? [String: Any]
            let usage = (kept.first?["pack"] as? [String: Any])?["usage"] as? [String]
            return kept.count == 1 && (image?["url"] as? String)?.hasPrefix("mxc://") == true && usage == ["emoticon"]
        }
        added.tap()
        composerHolds(":glaze_kiln:", "its name in the box")
        shot("own-emoji-added")

        // Who may change the room adds one for everyone in it, as an emoji and a sticker.
        try await sol.promote(mine.userId, in: roomId)
        try await eventually("the room's pack, Rhea's to add to as well", seconds: 60) {
            if !self.element("emoji-picture-pick").exists {
                self.element("add-emoji").tap()
                _ = self.element("emoji-picture-pick").waitForExistence(timeout: 10)
            }
            // (The question asks the server whose the room's pack is, which takes a moment.)
            for _ in 0..<6 {
                if self.app.buttons["emoji-room"].isEnabled { return true }
                try await Task.sleep(for: .milliseconds(500))
            }
            self.app.buttons["Cancel"].tap()
            return false
        }
        chooseLibraryPhoto(after: element("emoji-picture-pick"))
        try await eventually("the picture, named") { self.element("emoji-picture-pick").label.hasPrefix("IMG_") }
        write("lid", in: "emoji-name")
        app.buttons["emoji-room"].tap()
        app.buttons["emoji-both"].tap()
        app.buttons["emoji-add"].tap()
        XCTAssertTrue(app.buttons[":lid:"].waitForExistence(timeout: 60), "the emoji among the room's own")
        try await eventually("in the room's pack, for everyone, as both") {
            let images = try await sol.state("im.ponies.room_emotes", in: roomId)?["images"] as? [String: Any]
            let image = images?["lid"] as? [String: Any]
            return (image?["url"] as? String)?.hasPrefix("mxc://") == true && image?["usage"] == nil && images?["blobcat"] != nil
        }
    }

    /// Both personal shelves save the same pack. A change at another device after
    /// opening the picker must never cause an old picture to be silently saved.
    func testSavePersonalPackFromEmojiAndStickers() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "clay\(run)"
        let mine = try await lab.register(me, "clay-secret-1", signedIn: true)
        let room = "Clay works \(run)"
        let roomId = try await mine.createRoom(named: room, invite: [])
        try await mine.send("the kiln is cooling", to: roomId)
        let url = try await mine.uploadMedia(pngOf(.systemOrange, width: 48, height: 48), mime: "image/png")
        let type = "im.ponies.user_emotes"
        let pack = ["images": ["cone": ["url": url]]]
        try await mine.setAccountData(type, pack)
        signIn(lab, me, "clay-secret-1")
        touch(app.buttons["room \(room)"], until: message("the kiln is cooling"), "the room")
        touch(element("emoji-button"), until: app.buttons[":cone:"], "the account's own emoji")
        let save = element("own-pack-save")
        XCTAssertTrue(save.waitForExistence(timeout: 30))
        shot("own-pack-emoji")
        // A broken additional entry leaves the original picture in the picker.
        try await mine.setAccountData(type, ["images": ["cone": ["url": url], "broken": ["url": "bad"]]])
        save.tap()
        XCTAssertTrue(showing("Could not save this pack. Try again.").waitForExistence(timeout: 30))
        shot("own-pack-failed")
        app.alerts.buttons["OK"].tap()
        try await mine.setAccountData(type, pack)
        cancelPackSave("own-pack-save", shot: "own-pack-zip")
        touch(element("tab-Stickers"), until: element("sticker"), "the account's sticker")
        XCTAssertTrue(save.waitForExistence(timeout: 30))
        shot("own-pack-sticker")
        cancelPackSave("own-pack-save", shot: "own-sticker-zip")
        XCTAssertFalse(element("picked-sticker").exists)
    }

    private func openEmojiImport() async throws -> (Someone, String) {
        let lab = try Lab()
        let run = Lab.run
        let me = "clay\(run)"
        let mine = try await lab.register(me, "clay-secret-1", signedIn: true)
        let room = "Clay works \(run)"
        let roomId = try await mine.createRoom(named: room, invite: [])
        try await mine.send("the kiln is cooling", to: roomId)

        signIn(lab, me, "clay-secret-1")
        touch(app.buttons["room \(room)"], until: message("the kiln is cooling"), "the room")
        touch(element("emoji-button"), until: element("add-emoji"), "the emoji picker")
        touch(element("add-emoji"), until: element("emoji-picture-pick"), "the question")
        return (mine, roomId)
    }

    /// On its side and with the largest text: the notice comes before the picture, the name can
    /// be read while it is written, and the preview says what is not encrypted.
    func testLargeTextBeforeAddingAndImportingEmoji() async throws {
        app.launchArguments += ["-UIPreferredContentSizeCategoryName", "UICTContentSizeCategoryAccessibilityXXXL"]
        let picture = pngOf(.systemTeal, width: 48)
        app.launchEnvironment["SMALTINO_EMOJI_PASTE"] = String(decoding: try JSONEncoder().encode([[picture]]), as: UTF8.self)
        let (mine, roomId) = try await openEmojiImport()
        XCUIDevice.shared.orientation = .landscapeLeft
        addTeardownBlock { MainActor.assumeIsolated { XCUIDevice.shared.orientation = .portrait } }
        let window = app.windows.firstMatch
        try await eventually("a short screen") { window.frame.width > window.frame.height }
        let notice = element("emoji-pack-notice")
        XCTAssertTrue(notice.waitForExistence(timeout: 10))
        still(notice)
        XCTAssertEqual(notice.label, "Pack pictures are not encrypted. The server can see them.")
        XCTAssertLessThanOrEqual(notice.frame.maxY, element("emoji-picture-pick").frame.minY, "the notice before Picture")

        let name = element("emoji-name")
        reach(name, "the name below the notice")
        write("clay", in: "emoji-name")
        let keyboard = app.keyboards.firstMatch
        XCTAssertTrue(keyboard.waitForExistence(timeout: 10))
        still(keyboard)
        XCTAssertEqual(name.value as? String, "clay")
        XCTAssertLessThanOrEqual(name.frame.midY, keyboard.frame.minY, "the name can be read while editing")
        shot("emoji-name-large")
        name.typeText("\n")
        XCTAssertTrue(keyboard.waitForNonExistence(timeout: 10), "Done gives the space back to the form")
        XCTAssertEqual(name.value as? String, "clay")

        let paste = element("emoji-paste-pick")
        reach(paste, "the last choice below the name")
        touch(paste, until: element("emoji-zip-name"), "preview a pasted picture")
        let warning = element("emoji-zip-warning")
        reach(warning, "the warning above the preview")
        XCTAssertEqual(warning.label, "These emoji are for everyone in this room. The pictures are not encrypted. The server can see them.")
        let confirm = element("emoji-zip-import")
        XCTAssertTrue(confirm.isEnabled && confirm.isHittable)
        shot("emoji-preview-large")
        let events = try await mine.events(in: roomId)
        XCTAssertFalse(events.contains { ["m.room.image_pack", "im.ponies.room_emotes"].contains($0["type"] as? String ?? "") })
    }

    /// Open the bundled archive in the room owner's picker, stopping at the preview.
    private func previewEmojiZip(_ resource: String) async throws -> (Someone, String) {
        let zip = try XCTUnwrap(Bundle(for: PickerTests.self).url(forResource: resource, withExtension: "zip"))
        app.launchEnvironment["SMALTINO_EMOJI_ZIP"] = try Data(contentsOf: zip).base64EncodedString()
        let (mine, roomId) = try await openEmojiImport()
        let pick = element("emoji-zip-pick")
        reach(pick, "the room's owner can import a ZIP")
        let name = element("emoji-zip-name")
        touch(pick, until: name, "the preview of the new pack")
        XCTAssertEqual(name.value as? String, "Kiln emoji", "the file's name without its extension")
        return (mine, roomId)
    }

    /// Two pictures called clay.png with a broken one between them. The simulator
    /// removes the picked files as soon as they're read, before the user confirms.
    func testEmojiPicturesForTheRoom() async throws {
        let samples = [pngOf(.systemTeal, width: 48), Data([0]), pngOf(.magenta, width: 32)]
        app.launchEnvironment["SMALTINO_EMOJI_PICTURES"] = String(decoding: try JSONEncoder().encode(samples), as: UTF8.self)
        let (mine, roomId) = try await openEmojiImport()
        let pick = element("emoji-pictures-pick")
        let name = element("emoji-zip-name")
        reach(pick, "the room's owner can choose several pictures")
        XCTAssertEqual(pick.label, "Import pictures")
        XCTAssertTrue(element("emoji-zip-pick").exists, "ZIP is still a separate choice")
        touch(pick, until: name, "preview the selection")
        XCTAssertEqual(name.value as? String, "Emoji")
        XCTAssertTrue(showing("Ready to import 2 emoji. Skipped 1.").exists)
        XCTAssertTrue(showing("The pictures are not encrypted.").exists)
        XCTAssertTrue(app.staticTexts[":clay:"].exists)
        XCTAssertTrue(app.staticTexts[":clay_2:"].exists)
        shot("emoji-pictures-preview")
        app.navigationBars["Import pictures"].buttons.firstMatch.tap()
        XCTAssertTrue(name.waitForNonExistence(timeout: 10), "back discards this selection")
        let before = try await mine.events(in: roomId)
        XCTAssertFalse(before.contains { ["m.room.image_pack", "im.ponies.room_emotes"].contains($0["type"] as? String ?? "") })

        reach(pick, "another selection")
        touch(pick, until: name, "the preview again")
        write(" set", in: "emoji-zip-name")
        element("emoji-zip-import").tap()
        XCTAssertTrue(app.buttons[":clay:"].waitForExistence(timeout: 60))
        XCTAssertTrue(app.buttons[":clay_2:"].exists)
        try await eventually("both names kept in selection order with the same pictures as in the preview") {
            try await mine.events(in: roomId).contains { event in
                guard event["type"] as? String == "m.room.image_pack",
                      let content = event["content"] as? [String: Any],
                      let pack = content["pack"] as? [String: Any], pack["display_name"] as? String == "Emoji set",
                      let images = content["images"] as? [String: [String: Any]], images.count == 2 else { return false }
                return ["clay": 48, "clay_2": 32].allSatisfy { name, width in
                    guard let image = images[name], let info = image["info"] as? [String: Any] else { return false }
                    return info["w"] as? Int == width && (image["url"] as? String)?.hasPrefix("mxc://") == true
                }
            }
        }
    }

    /// Files in Z/sets precede a/ by UTF-8 bytes. Both pictures are called clay,
    /// so the widths in the resulting room state tell which one got each name.
    func testEmojiFolderForTheRoom() async throws {
        let samples = [pngOf(.systemTeal, width: 52), pngOf(.magenta, width: 36)]
        app.launchEnvironment["SMALTINO_EMOJI_FOLDER"] = String(decoding: try JSONEncoder().encode(samples), as: UTF8.self)
        let (mine, roomId) = try await openEmojiImport()
        let pick = element("emoji-folder-pick")
        reach(pick, "the room's owner can choose a folder")
        XCTAssertEqual(pick.label, "Import folder")
        XCTAssertEqual(element("emoji-folder-includes").label, "Includes pictures in subfolders.")
        let name = element("emoji-zip-name")
        touch(pick, until: name, "preview the nested pictures")
        XCTAssertEqual(name.value as? String, "Emoji", "the selected directory's name stays private")
        XCTAssertTrue(showing("Ready to import 2 emoji. Skipped 2.").exists, "only the broken and oversized pictures count as skipped")
        XCTAssertTrue(showing("The pictures are not encrypted.").exists)
        XCTAssertTrue(app.staticTexts[":clay:"].exists)
        XCTAssertTrue(app.staticTexts[":clay_2:"].exists)
        shot("emoji-folder-preview")
        app.navigationBars["Import folder"].buttons.firstMatch.tap()
        XCTAssertTrue(name.waitForNonExistence(timeout: 10), "discard the entire preview")
        let before = try await mine.events(in: roomId)
        XCTAssertFalse(before.contains { ["m.room.image_pack", "im.ponies.room_emotes"].contains($0["type"] as? String ?? "") })

        reach(pick, "choose again after cancelling")
        touch(pick, until: name, "a fresh selection")
        element("emoji-zip-import").tap()
        XCTAssertTrue(app.buttons[":clay:"].waitForExistence(timeout: 60))
        XCTAssertTrue(app.buttons[":clay_2:"].exists)
        try await eventually("the original pictures under the names shown, even after the folder was removed") {
            try await mine.events(in: roomId).contains { event in
                guard event["type"] as? String == "m.room.image_pack",
                      let content = event["content"] as? [String: Any],
                      let pack = content["pack"] as? [String: Any], pack["display_name"] as? String == "Emoji",
                      let images = content["images"] as? [String: [String: Any]], images.count == 2 else { return false }
                return ["clay": 52, "clay_2": 36].allSatisfy { name, width in
                    guard let image = images[name], let info = image["info"] as? [String: Any] else { return false }
                    return info["w"] as? Int == width && (image["url"] as? String)?.hasPrefix("mxc://") == true
                }
            }
        }
    }

    private func refuseEmojiFolder(_ fixture: String, saying message: String) async throws {
        app.launchEnvironment["SMALTINO_EMOJI_FOLDER"] = fixture
        _ = try await openEmojiImport()
        let pick = element("emoji-folder-pick")
        reach(pick, "choose the folder")
        touch(pick, until: showing(message), "why this folder cannot be imported")
        XCTAssertFalse(element("emoji-zip-import").isEnabled)
        XCTAssertFalse(element("emoji-zip-name").exists)
        app.navigationBars["Import folder"].buttons.firstMatch.tap()
        reach(pick, "ready to choose again")
    }

    func testAnEmptyEmojiFolderCannotBeImported() async throws {
        try await refuseEmojiFolder("[]", saying: "No usable pictures in this folder.")
    }

    func testLargePicturesStillCountTowardsTheEmojiFolderLimit() async throws {
        try await refuseEmojiFolder("too-large", saying: "Could not read the folder. Check access and select up to 16 MiB of pictures.")
    }

    /// The simulator offers item providers instead of touching the system clipboard.
    func testPastedPicturesForTheRoomsEmoji() async throws {
        let pictures = [pngOf(.systemTeal, width: 48), pngOf(.magenta, width: 32), pngOf(.orange, width: 36), Data([0])]
        app.launchEnvironment["SMALTINO_EMOJI_PASTE"] = String(decoding: try JSONEncoder().encode([pictures]), as: UTF8.self)
        let (mine, roomId) = try await openEmojiImport()
        let pick = element("emoji-paste-pick")
        reach(pick, "the owner can paste pictures")
        XCTAssertEqual(pick.label, "Paste pictures")
        let name = element("emoji-zip-name")
        touch(pick, until: name, "preview the pasted pictures")
        XCTAssertEqual(name.value as? String, "Emoji")
        XCTAssertTrue(showing("Ready to import 3 emoji. Skipped 1.").exists)
        XCTAssertTrue(showing("The pictures are not encrypted.").exists)
        for word in [":clay:", ":clay_2:", ":emoji:"] {
            XCTAssertTrue(app.staticTexts[word].exists, "a duplicate filename and a name without letters")
        }
        shot("emoji-paste-preview")
        let before = try await mine.events(in: roomId)
        XCTAssertFalse(before.contains { ["m.room.image_pack", "im.ponies.room_emotes"].contains($0["type"] as? String ?? "") })
        write(" set", in: "emoji-zip-name")
        element("emoji-zip-import").tap()
        XCTAssertTrue(app.buttons[":clay:"].waitForExistence(timeout: 60))
        try await eventually("the three pasted pictures with their original widths and names in paste order") {
            try await mine.events(in: roomId).contains { event in
                guard event["type"] as? String == "m.room.image_pack",
                      let content = event["content"] as? [String: Any],
                      let pack = content["pack"] as? [String: Any], pack["display_name"] as? String == "Emoji set",
                      let images = content["images"] as? [String: [String: Any]], images.count == 3 else { return false }
                return ["clay": 48, "clay_2": 32, "emoji": 36].allSatisfy { name, width in
                    guard let image = images[name], let info = image["info"] as? [String: Any] else { return false }
                    return info["w"] as? Int == width && (image["url"] as? String)?.hasPrefix("mxc://") == true
                }
            }
        }
    }

    func testPastingEmojiCannotKeepAnEarlierPreview() async throws {
        let picture = pngOf(.systemTeal, width: 48)
        let selections: [[Data]] = [[picture], [picture, Data()], []]
        app.launchEnvironment["SMALTINO_EMOJI_PASTE"] = String(decoding: try JSONEncoder().encode(selections), as: UTF8.self)
        let (mine, roomId) = try await openEmojiImport()
        let pick = element("emoji-paste-pick")
        let name = element("emoji-zip-name")
        reach(pick, "paste a picture")
        touch(pick, until: name, "a valid preview")
        XCTAssertTrue(app.staticTexts[":clay:"].exists)
        app.navigationBars["Paste pictures"].buttons.firstMatch.tap()
        XCTAssertTrue(name.waitForNonExistence(timeout: 10), "discard the pasted picture")
        // A provider fails after a valid picture. The last paste offers only text.
        for reason in ["Could not paste pictures. Check access and copy up to 16 MiB of pictures.",
                       "No usable pictures on the clipboard."] {
            reach(pick, "paste again")
            touch(pick, until: showing(reason), "explain why the paste could not be used")
            XCTAssertFalse(name.exists)
            XCTAssertFalse(element("emoji-zip-import").isEnabled)
            XCTAssertFalse(app.staticTexts[":clay:"].exists)
            app.navigationBars["Paste pictures"].buttons.firstMatch.tap()
        }
        reach(element("emoji-pictures-pick"), "picking files is still available")
        let events = try await mine.events(in: roomId)
        XCTAssertFalse(events.contains { ["m.room.image_pack", "im.ponies.room_emotes"].contains($0["type"] as? String ?? "") })
    }

    /// A ZIP from Files, checked and named before any emoji are added to the room.
    func testEmojiZipForTheRoom() async throws {
        let (mine, roomId) = try await previewEmojiZip("emoji")
        XCTAssertTrue(showing("Ready to import 2 emoji. Skipped 1.").exists)
        XCTAssertTrue(showing("The pictures are not encrypted.").exists)
        XCTAssertTrue(app.staticTexts[":wave:"].exists)
        XCTAssertTrue(app.staticTexts[":party-cat:"].exists)
        shot("emoji-zip-preview")
        let before = try await mine.events(in: roomId)
        XCTAssertFalse(before.contains { ["m.room.image_pack", "im.ponies.room_emotes"].contains($0["type"] as? String ?? "") })

        write(" set", in: "emoji-zip-name")
        element("emoji-zip-import").tap()
        XCTAssertTrue(app.buttons[":wave:"].waitForExistence(timeout: 60), "the new room emoji in the picker")
        XCTAssertTrue(app.buttons[":party-cat:"].exists)
        XCTAssertTrue(app.staticTexts["Kiln emoji set"].exists, "under the chosen pack name")
        try await eventually("both pictures saved in a named room pack") {
            try await mine.events(in: roomId).contains { event in
                guard let key = event["state_key"] as? String, !key.isEmpty,
                      let content = event["content"] as? [String: Any],
                      let pack = content["pack"] as? [String: Any], pack["display_name"] as? String == "Kiln emoji set",
                      let images = content["images"] as? [String: [String: Any]] else { return false }
                return images.count == 2 && ["wave", "party-cat"].allSatisfy {
                    (images[$0]?["url"] as? String)?.hasPrefix("mxc://") == true
                }
            }
        }
    }

    /// The two manifests name different files. The preview and the room must agree
    /// on which name goes with the nested PNG and which goes with the GIF.
    func testEmojiZipReadsBothManifests() async throws {
        let (mine, roomId) = try await previewEmojiZip("emoji-names")
        XCTAssertTrue(showing("Ready to import 2 emoji. Skipped 0.").exists)
        XCTAssertTrue(app.staticTexts[":blue_cup:"].exists)
        XCTAssertTrue(app.staticTexts[":clay-cat:"].exists)
        XCTAssertFalse(app.staticTexts[":79fe:"].exists)
        XCTAssertFalse(app.staticTexts[":18bc:"].exists)
        shot("emoji-zip-names")
        let before = try await mine.events(in: roomId)
        XCTAssertFalse(before.contains { ["m.room.image_pack", "im.ponies.room_emotes"].contains($0["type"] as? String ?? "") })

        element("emoji-zip-import").tap()
        XCTAssertTrue(app.buttons[":blue_cup:"].waitForExistence(timeout: 60))
        XCTAssertTrue(app.buttons[":clay-cat:"].exists)
        try await eventually("both names kept with the right pictures in the room") {
            try await mine.events(in: roomId).contains { event in
                guard event["type"] as? String == "m.room.image_pack",
                      let key = event["state_key"] as? String, !key.isEmpty,
                      let content = event["content"] as? [String: Any],
                      let images = content["images"] as? [String: [String: Any]], images.count == 2 else { return false }
                return ["blue_cup": "image/png", "clay-cat": "image/gif"].allSatisfy { name, mime in
                    guard let image = images[name], let info = image["info"] as? [String: Any] else { return false }
                    return info["mimetype"] as? String == mime && (image["url"] as? String)?.hasPrefix("mxc://") == true
                }
            }
        }
    }

    /// Sticker packs: the room's, sent with a touch once it lies ready above the box (with
    /// words, as the picture it is); taken along to every room; and a pack of one's own, kept
    /// with the account, into which the stickers that come with the app go with one touch.
    func testStickersOfTheRoomAndOfOnesOwn() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "tess\(run)"
        let mine = try await lab.register(me, "tess-secret-1", signedIn: true)
        let ugo = try await lab.register("ugo\(run)", "ugo-secret-1", signedIn: true)
        let room = "Stickers \(run)"
        let roomId = try await ugo.createRoom(named: room, invite: [mine.userId])
        // Ugo, whose room it is, puts a picture in its pack.
        let wave = try await ugo.uploadMedia(pngOf(.systemTeal, width: 64, height: 48), mime: "image/png", named: "wave.png")
        try await ugo.setState("im.ponies.room_emotes", [
            "pack": ["display_name": "Studio pack"],
            "images": ["wave": ["url": wave, "body": "a wave", "info": ["w": 64, "h": 48, "mimetype": "image/png"]]],
        ], in: roomId)
        try await ugo.send("any stickers yet?", to: roomId)

        signIn(lab, me, "tess-secret-1")
        accept(room, saying: "any stickers yet?")
        let composer = element("composer")

        // One picker for all that goes into a message besides words; without a key for
        // Giphy in the build, emoji and stickers only.
        tap(element("emoji-button"), until: element("tab-Stickers"), "the picker's tabs")
        XCTAssertFalse(element("tab-GIFs").exists, "no GIFs without a key for Giphy")
        element("tab-Stickers").tap()
        let sticker = app.buttons.matching(NSPredicate(format: "identifier == 'sticker' AND label == 'a wave'")).firstMatch
        XCTAssertTrue(sticker.waitForExistence(timeout: 30), "the room's sticker")
        XCTAssertTrue(app.staticTexts["Studio pack"].exists, "under the name of its pack")
        // (One way to add a picture: to the pack of one's own. The room's is Ugo's to change.)
        XCTAssertEqual(app.buttons.matching(identifier: "sticker-add").count, 1, "the room's pack is Ugo's to change")
        checkPackNotice("sticker-pack-notice")
        shot("stickers")
        // Chosen, it lies ready above the box and the picker has gone; nothing is sent yet.
        sticker.tap()
        XCTAssertTrue(element("picked-sticker").waitForExistence(timeout: 10), "the sticker, ready above the box")
        XCTAssertTrue(element("tab-Stickers").waitForNonExistence(timeout: 10), "the picker gone")
        XCTAssertFalse(app.buttons["record"].exists, "to be sent, not a voice message recorded")
        shot("sticker-ready")
        let stickersAtUgo = { try await ugo.events(in: roomId).filter { $0["type"] as? String == "m.sticker" } }
        let noneYet = try await stickersAtUgo()
        XCTAssertTrue(noneYet.isEmpty, "not sent yet")
        // It waits with its conversation, as words do: left and come back to, it lies ready still.
        back()
        let row = app.buttons["room \(room)"]
        XCTAssertTrue(row.waitForExistence(timeout: 30), "the list of rooms")
        tap(row, until: composer, "the conversation again")
        XCTAssertTrue(element("picked-sticker").waitForExistence(timeout: 10), "the sticker, still ready above the box")
        app.buttons["send"].tap()
        XCTAssertTrue(element("picked-sticker").waitForNonExistence(timeout: 10), "nothing left above the box")
        try await eventually("the sticker at Ugo, as a sticker") {
            try await stickersAtUgo().contains { event in
                let content = event["content"] as? [String: Any]
                return content?["url"] as? String == wave && content?["body"] as? String == "a wave"
            }
        }
        XCTAssertTrue(element("media").waitForExistence(timeout: 30), "the sticker in the conversation")

        // A sticker cannot carry words: with words it goes as the picture it is, the words under it.
        tap(element("emoji-button"), until: sticker, "the picker again, on the tab it was left on")
        sticker.tap()
        XCTAssertTrue(element("picked-sticker").waitForExistence(timeout: 10), "the sticker, ready again")
        composer.tap()
        composer.typeText("hello from the wheel")
        app.buttons["send"].tap()
        try await eventually("the picture with its words at Ugo") {
            try await ugo.events(in: roomId).contains { event in
                let content = event["content"] as? [String: Any]
                return content?["msgtype"] as? String == "m.image" && content?["body"] as? String == "hello from the wheel"
                    && content?["filename"] as? String == "a wave"
            }
        }
        XCTAssertTrue(message("hello from the wheel").waitForExistence(timeout: 30), "the words here")

        // Taken along to every room, or not: kept with the account.
        tap(element("emoji-button"), until: element("pack-everywhere"), "the room's pack, to take along")
        XCTAssertEqual(element("pack-everywhere").label, "Use in every room")
        element("pack-everywhere").tap()
        // (A tick drawn before the words: no glyph in them.)
        try await eventually("said to be in every room") { self.element("pack-everywhere").label == "In every room" }
        shot("pack-everywhere")
        try await eventually("kept with the account") {
            let rooms = await mine.accountData("m.image_pack.rooms")?["rooms"] as? [String: Any]
            return rooms?[roomId] != nil
        }

        // A pack of one's own, there in every room: the stickers that come with the app are
        // put into it with one touch, with whom they are owed to.
        let bundled = element("add-openmoji")
        XCTAssertTrue(bundled.waitForExistence(timeout: 30), "the offer of the stickers that come with the app")
        bundled.tap()
        try await eventually("the stickers that come with the app, in Tess's own pack", seconds: 180) {
            self.app.buttons.matching(identifier: "sticker").count >= 12 && !bundled.exists
        }
        XCTAssertTrue(showing("All emojis designed by OpenMoji").waitForExistence(timeout: 10), "whom they are owed to")
        shot("openmoji")
        try await eventually("kept in a room of one's own, all of them") {
            let kept = await mine.ownPacks().first
            let images = kept?["images"] as? [String: Any] ?? [:]
            let owed = (kept?["pack"] as? [String: Any])?["attribution"] as? String ?? ""
            return images.count >= 30 && images.keys.allSatisfy { $0.hasPrefix("openmoji_") } && owed.contains("OpenMoji")
        }
        // One of them, sent.
        let grinning = app.buttons.matching(NSPredicate(format: "identifier == 'sticker' AND label == 'Grinning face'")).firstMatch
        XCTAssertTrue(grinning.waitForExistence(timeout: 30), "one of one's own stickers")
        grinning.tap()
        XCTAssertTrue(element("picked-sticker").waitForExistence(timeout: 10), "ready above the box")
        app.buttons["send"].tap()
        try await eventually("one's own sticker at Ugo") {
            try await stickersAtUgo().contains { ($0["content"] as? [String: Any])?["body"] as? String == "Grinning face" }
        }
    }

    /// A sticker stands on nothing: through its clear parts the conversation shows, one's own
    /// (sent from the picker) as another's (sent as Element sends one), in light, dark and
    /// black; so does a picture of one's own with clear parts, its size said or not. (On the
    /// web one's own sticker stood on a grey box there, its message's ground; here a picture
    /// whose size was not said kept a grey ground, 2026-12-01.) Read off the screen: in a clear
    /// corner (the bottom left: the time is in the other) the conversation's ground, as beside
    /// the picture; in the middle the disc, whose colour says which picture it is.
    func testAStickerHasNoGroundBehindItsClearParts() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "tess\(run)"
        let mine = try await lab.register(me, "tess-secret-1", signedIn: true)
        let ugo = try await lab.register("ugo\(run)", "ugo-secret-1", signedIn: true)
        let room = "Clear \(run)"
        let roomId = try await ugo.createRoom(named: room, invite: [mine.userId])
        try await mine.join(roomId)
        // Four discs on clear ground, each of its own colour.
        let discs: [(what: String, colour: Colour)] = [
            ("one's own picture", Colour(red: 40, green: 160, blue: 60)),
            ("one's own picture of a size not said", Colour(red: 30, green: 90, blue: 200)),
            ("another's sticker", Colour(red: 190, green: 40, blue: 150)),
            ("one's own sticker", Colour(red: 230, green: 120, blue: 20)),
        ]
        var at: [String] = []
        for disc in discs {
            at.append(try await ugo.uploadMedia(clearDisc(disc.colour.ui), mime: "image/png", named: "disc.png"))
        }
        let sized: [String: Any] = ["mimetype": "image/png", "w": 96, "h": 96]
        // Ugo's room's pack holds the one Tess sends from the picker.
        try await ugo.setState("im.ponies.room_emotes", [
            "pack": ["display_name": "Clear pack"],
            "images": ["disc": ["url": at[3], "body": "a disc", "info": sized]],
        ], in: roomId)
        // Tess's pictures from another of her devices, with the size said and without; then
        // Ugo's sticker, as Element sends one.
        try await mine.sendEvent("m.room.message", ["msgtype": "m.image", "body": "clear.png", "url": at[0], "info": sized], to: roomId)
        try await mine.sendEvent("m.room.message", ["msgtype": "m.image", "body": "unsized.png", "url": at[1], "info": ["mimetype": "image/png"]], to: roomId)
        try await ugo.sendEvent("m.sticker", ["body": "a cone", "url": at[2], "info": sized], to: roomId)

        signIn(lab, me, "tess-secret-1")
        let row = app.buttons["room \(room)"]
        let composer = element("composer")
        XCTAssertTrue(row.waitForExistence(timeout: 60), "the room in the list")
        tap(row, until: composer, "the conversation")
        // Tess's own sticker, from the room's pack, as the picker sends one.
        tap(element("emoji-button"), until: element("tab-Stickers"), "the picker's tabs")
        element("tab-Stickers").tap()
        let sticker = app.buttons.matching(NSPredicate(format: "identifier == 'sticker' AND label == 'a disc'")).firstMatch
        XCTAssertTrue(sticker.waitForExistence(timeout: 30), "the room's sticker")
        sticker.tap()
        XCTAssertTrue(element("picked-sticker").waitForExistence(timeout: 10), "the sticker, ready above the box")
        app.buttons["send"].tap()
        XCTAssertTrue(element("picked-sticker").waitForNonExistence(timeout: 10), "nothing left above the box")
        try await eventually("Tess's sticker sent as one") {
            try await ugo.events(in: roomId).contains { event in
                event["type"] as? String == "m.sticker" && (event["content"] as? [String: Any])?["body"] as? String == "a disc"
            }
        }

        // (What is not as it should be is told at the end, after every look's picture.)
        var wrong: [String] = []
        for (look, segment) in [("light", "Light"), ("dark", "Dark"), ("black", "Black")] {
            back()
            XCTAssertTrue(row.waitForExistence(timeout: 30), "the list of rooms")
            appearance(segment)
            tap(row, until: composer, "the conversation, in \(look)")
            settle()
            shot("sticker-own-\(look)")
            // Each picture as it comes into sight, going back from the latest.
            var seen = Set<String>()
            let width = app.windows.firstMatch.frame.width
            for _ in 0..<12 where seen.count < discs.count {
                let top = app.navigationBars.firstMatch.frame.maxY
                let bottom = composer.frame.minY
                // (One in sight that is not drawn yet is waited for, not scrolled past.)
                var waiting = false
                for picture in app.descendants(matching: .any).matching(identifier: "media").allElementsBoundByIndex {
                    let frame = picture.frame
                    // (Where it is looked at in sight, its middle and its clear corner: the bar
                    // over the conversation is of glass, and a picture under it still counts.)
                    let y = frame.minY + frame.height * 0.88
                    guard frame.height > 40, frame.midY > top + 8, y < bottom - 8,
                          let middle = pixel(at: CGPoint(x: frame.midX, y: frame.midY)) else { continue }
                    // (The disc nearest in colour, if near at all: a picture's colours on the
                    // screen are not quite those it was drawn in.)
                    let apart = { (colour: Colour) in abs(colour.red - middle.red) + abs(colour.green - middle.green) + abs(colour.blue - middle.blue) }
                    guard let disc = discs.min(by: { apart($0.colour) < apart($1.colour) }), apart(disc.colour) < 90 else {
                        waiting = true
                        continue
                    }
                    guard !seen.contains(disc.what) else { continue }
                    // (One's own stands at the right, with the conversation to its left; another's the other way.)
                    let beside = frame.minX > width - frame.maxX ? frame.minX / 2 : (frame.maxX + width) / 2
                    guard let corner = pixel(at: CGPoint(x: frame.minX + frame.width * 0.12, y: y)),
                          let ground = pixel(at: CGPoint(x: beside, y: y)) else { continue }
                    seen.insert(disc.what)
                    note("\(disc.what) (\(look)): \(corner) in its clear corner, \(ground) beside it")
                    if corner.differs(ground) { wrong.append("\(disc.what) (\(look)): \(corner) in its clear corner, not the conversation's \(ground)") }
                }
                if waiting {
                    settle()
                } else if seen.count < discs.count {
                    // Back by a third of the screen, held so that it goes no further: a swipe
                    // went past a picture in one go.
                    let from = app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.35))
                    from.press(forDuration: 0.1, thenDragTo: from.withOffset(CGVector(dx: 0, dy: (bottom - top) / 3)))
                    settle()
                }
            }
            let missed = Set(discs.map(\.what)).subtracting(seen)
            if !missed.isEmpty { wrong.append("not looked at in \(look): \(missed.sorted().joined(separator: ", "))") }
        }
        back()
        XCTAssertTrue(row.waitForExistence(timeout: 30), "the list of rooms")
        appearance("Light")
        XCTAssertTrue(wrong.isEmpty, wrong.joined(separator: "\n"))
    }

    /// Who may change the room adds pictures to its pack, and takes one out again after a
    /// long press on it.
    func testPicturesAreAddedToARoomsPackAndTakenOut() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "vera\(run)"
        let mine = try await lab.register(me, "vera-secret-1", signedIn: true)
        let wim = try await lab.register("wim\(run)", "wim-secret-1", signedIn: true)
        let room = "Pack \(run)"
        let roomId = try await wim.createRoom(named: room, invite: [mine.userId])
        try await wim.send("the pack is yours to fill", to: roomId)

        signIn(lab, me, "vera-secret-1")
        accept(room, saying: "the pack is yours to fill")
        try await wim.promote(mine.userId, in: roomId)
        // (Asked again until the room is Vera's to change: the picker reads the packs as it opens.)
        // The second of the two ways to add: the first is to the pack of one's own, above it.
        let add = app.buttons.matching(identifier: "sticker-add").element(boundBy: 1)
        try await eventually("the way to add a picture to the room's pack", seconds: 60) {
            if !self.element("tab-Stickers").exists {
                self.element("emoji-button").tap()
                _ = self.element("tab-Stickers").waitForExistence(timeout: 10)
                self.element("tab-Stickers").tap()
            }
            if add.waitForExistence(timeout: 5) { return true }
            self.element("emoji-button").tap()
            _ = self.element("tab-Stickers").waitForNonExistence(timeout: 5)
            return false
        }
        XCTAssertTrue(app.staticTexts[room].exists, "the room's pack, by the room's name until it has one of its own")
        checkPackNotice("sticker-pack-notice")
        shot("pack-to-fill")
        // (A plus drawn over the word: no glyph in it.)
        looks(add.label == "Add", "the way to add a picture, in a word: \(add.label)")
        // A picture from the library, chosen in iOS's own picker.
        let photo = app.images.matching(identifier: "PXGGridLayout-Info").firstMatch
        tap(add, until: photo, "the photos of the library")
        photo.tap()
        // (iOS's picker's own button: the packs' own ways to add say "Add" too, under it.)
        let picker = app.buttons.matching(NSPredicate(format: "identifier != 'sticker-add'"))
        let done = picker["Add"].exists ? picker["Add"] : picker["Done"]
        XCTAssertTrue(done.waitForExistence(timeout: 10), "the picker's button to add what was chosen")
        done.tap()
        let added = app.buttons.matching(identifier: "sticker").firstMatch
        XCTAssertTrue(added.waitForExistence(timeout: 60), "the picture, a sticker of the room's now")
        var name = ""
        try await eventually("in the room's pack, for everyone") {
            let images = try await wim.state("m.room.image_pack", in: roomId)?["images"] as? [String: Any] ?? [:]
            name = images.keys.first ?? ""
            return images.count == 1 && name.hasPrefix("IMG_") && ((images[name] as? [String: Any])?["url"] as? String)?.hasPrefix("mxc://") == true
        }
        shot("pack-filled")

        // Taken out again, asked first.
        press(added, until: element("sticker-take-out"), "what a long press on it offers")
        element("sticker-take-out").tap()
        let asked = app.alerts.firstMatch
        XCTAssertTrue(asked.waitForExistence(timeout: 10), "asked first")
        XCTAssertTrue(asked.staticTexts["Where it was sent before, it stays."].exists)
        asked.buttons["Take out"].tap()
        XCTAssertTrue(added.waitForNonExistence(timeout: 30), "gone from the pack here")
        try await eventually("and from the room's pack") {
            let images = try await wim.state("m.room.image_pack", in: roomId)?["images"] as? [String: Any] ?? [:]
            return images.isEmpty
        }
    }

    /// Whoever may change a room's packs makes one, with nothing in it; puts a picture in, says
    /// anew what it is, and deletes it, which is asked first.
    func testARoomsPackIsMadeFilledDescribedAndDeleted() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "pam\(run)"
        let mine = try await lab.register(me, "pam-secret-1", signedIn: true)
        let room = "Kiln \(run)"
        let roomId = try await mine.createRoom(named: room, invite: [])
        try await mine.send("the kiln is cooling", to: roomId)
        // The packs the room holds, by what was last put under each key (a deleted one is empty),
        // and what a pack says of itself.
        func held() async throws -> [[String: Any]] {
            var seen: Set<String> = []
            return try await mine.events(in: roomId)
                .filter { $0["type"] as? String == "m.room.image_pack" && seen.insert($0["state_key"] as? String ?? "").inserted }
                .compactMap { $0["content"] as? [String: Any] }.filter { !$0.isEmpty }
        }
        func said(_ pack: [String: Any]?) -> [String: Any] { pack?["pack"] as? [String: Any] ?? [:] }

        signIn(lab, me, "pam-secret-1")
        touch(app.buttons["room \(room)"], until: message("the kiln is cooling"), "the room")
        touch(app.buttons["room-title"], until: element("threads-row"), "the room's info")
        // There for who may make a pack, though the room has none yet.
        XCTAssertTrue(element("packs-row").waitForExistence(timeout: 30), "the way to the room's emoji and stickers")
        touch(element("packs-row"), until: element("pack-new"), "the way to make a pack")
        XCTAssertTrue(app.staticTexts["This room has no emoji or stickers of its own."].waitForExistence(timeout: 10))
        shot("packs-none")
        touch(element("pack-new"), until: element("pack-name"), "the form")
        XCTAssertFalse(element("pack-form-save").isEnabled, "a pack has a name")
        write("Glazes", in: "pack-name")
        // (Done puts the keyboard away, which stands over what comes below.)
        write("Drawn by the club\n", in: "pack-credit")
        reach(element("pack-use-emoji"), "what the pack is for")
        element("pack-use-emoji").tap()
        shot("pack-new")
        element("pack-form-save").tap()
        let pack = element("room-pack")
        XCTAssertTrue(pack.waitForExistence(timeout: 30), "the pack, empty")
        XCTAssertTrue(pack.label.contains("Glazes"), pack.label)
        XCTAssertTrue(pack.label.contains("No pictures yet · Emoji · Drawn by the club"), pack.label)
        XCTAssertFalse(element("pack-everywhere").exists, "nothing in it to take along")
        XCTAssertFalse(element("packs-share").exists, "nothing to share yet")
        let first = try await held()
        XCTAssertEqual(first.count, 1)
        XCTAssertEqual(said(first.first)["display_name"] as? String, "Glazes")
        XCTAssertEqual(said(first.first)["attribution"] as? String, "Drawn by the club")
        XCTAssertEqual(said(first.first)["usage"] as? [String], ["emoticon"])

        // A picture from the library, chosen in iOS's own picker.
        XCTAssertEqual(element("packs-notice").label, "Pack pictures are not encrypted. The server can see them.")
        let photo = app.images.matching(identifier: "PXGGridLayout-Info").firstMatch
        tap(element("pack-add"), until: photo, "the photos of the library")
        photo.tap()
        let done = app.buttons["Add"].exists ? app.buttons["Add"] : app.buttons["Done"]
        XCTAssertTrue(done.waitForExistence(timeout: 10), "the picker's button to add what was chosen")
        done.tap()
        XCTAssertTrue(element("pack-picture").waitForExistence(timeout: 60), "the picture in the pack")
        XCTAssertTrue(element("packs-share").waitForExistence(timeout: 10), "the room's link, to give the pack to others")
        shot("packs-keeper")

        // Said anew, with a picture that stands for it. What is in it stays.
        reach(element("pack-edit"), "the way to change it")
        touch(element("pack-edit"), until: element("pack-name"), "the form, filled in")
        XCTAssertEqual(element("pack-name").value as? String, "Glazes")
        write(" and slips\n", in: "pack-name")
        chooseLibraryPhoto(after: element("pack-picture-pick"))
        XCTAssertTrue(element("pack-picture-remove").waitForExistence(timeout: 30), "a picture chosen")
        reach(element("pack-use-both"), "what the pack is for")
        element("pack-use-both").tap()
        shot("pack-edit")
        element("pack-form-save").tap()
        try await eventually("the pack as it is said to be now") {
            let now = try await held().first
            return (said(now)["display_name"] as? String)?.contains("and slips") == true
                && (said(now)["avatar_url"] as? String)?.hasPrefix("mxc://") == true
                && (now?["images"] as? [String: Any])?.count == 1
        }

        // Deleted, asked first.
        XCTAssertTrue(element("pack-name").waitForNonExistence(timeout: 30), "the form gone")
        reach(element("pack-edit"), "the way to change it")
        touch(element("pack-edit"), until: element("pack-name"), "the form again")
        reach(element("pack-delete"), "the way to delete it")
        element("pack-delete").tap()
        let asked = app.alerts.firstMatch
        XCTAssertTrue(asked.waitForExistence(timeout: 10), "asked first")
        XCTAssertTrue(asked.staticTexts["The pack goes for everyone in this room. Messages sent with its pictures keep them."].exists)
        shot("pack-delete")
        let before = try await held()
        XCTAssertEqual(before.count, 1, "nothing goes before the answer")
        asked.buttons["Delete"].tap()
        XCTAssertTrue(app.staticTexts["This room has no emoji or stickers of its own."].waitForExistence(timeout: 30))
        // (The app read the room's state, which has it at once. Synapse's history, read here, comes
        // after what others are writing at that moment.)
        try await eventually("gone for everyone") { try await held().isEmpty }
    }

    /// A link to a room shows its packs. Adding them joins the room, which is said before it is done.
    func testPacksFromALinkAreShownBeforeTheirRoomIsJoined() async throws {
        let (mine, _) = try await openEmojiImport()
        let run = Lab.run
        let kit = try await mine.lab.register("kit\(run)", "kit-secret-1", signedIn: true)
        let shelf = try await kit.createPublicRoom(named: "Open shelf \(run)", alias: "open-shelf-\(run)")
        let url = try await kit.uploadMedia(pngOf(.systemOrange, width: 48, height: 48), mime: "image/png")
        try await kit.setState("m.room.history_visibility", ["history_visibility": "world_readable"], in: shelf)
        try await kit.setState("m.room.image_pack", key: "slips", ["pack": ["display_name": "Slips"], "images": ["ochre": ["url": url]]], in: shelf)
        let server = kit.userId.split(separator: ":", maxSplits: 1)[1]

        reach(element("packs-from-link"), "the way in for a link")
        touch(element("packs-from-link"), until: element("packs-link"), "the page for a link")
        XCTAssertFalse(element("packs-look").isEnabled, "no link yet")
        // (Its title whole at the head of the page: the bar has no room for it beside "Join and add".)
        let title = element("page-title")
        XCTAssertEqual(title.label, "Add packs from a link")
        XCTAssertTrue(app.windows.firstMatch.frame.contains(title.frame), "on the page: \(title.frame)")
        writeAtOnce("https://matrix.to/#/#open-shelf-\(run):\(server)", in: "packs-link")
        element("packs-look").tap()
        let pack = element("linked-pack")
        XCTAssertTrue(pack.waitForExistence(timeout: 30), "the pack behind the link")
        XCTAssertTrue(pack.label.contains("Slips"), pack.label)
        XCTAssertTrue(element("room-preview").label.contains("Open shelf \(run)"), element("room-preview").label)
        XCTAssertEqual(element("packs-joining").label,
                       "You are not in this room. Adding its packs joins it first: the people there can see that you are in it.")
        var people = try await kit.joined(in: shelf)
        XCTAssertFalse(people.contains(mine.userId), "looking joins nothing")
        shot("packs-from-link")
        element("packs-join").tap()
        XCTAssertTrue(pack.waitForNonExistence(timeout: 60), "the sheet gone")
        people = try await kit.joined(in: shelf)
        XCTAssertTrue(people.contains(mine.userId), "joined, once that was answered")
        XCTAssertTrue(app.buttons[":ochre:"].waitForExistence(timeout: 30), "its emoji in the picker")
    }

    /// GIFs from Giphy, where the build was given a key: searched for, and the one chosen is
    /// fetched and lies ready above the box, to be sent as a picture. (The tests never call
    /// Giphy: started with `--giphy-stand-in` the app answers for it itself, with one small
    /// GIF, so that everything but Giphy's own answer is as in a build with a key.)
    func testAGifIsSearchedForAndSentAsAPicture() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "xan\(run)"
        let mine = try await lab.register(me, "xan-secret-1", signedIn: true)
        let yara = try await lab.register("yara\(run)", "yara-secret-1", signedIn: true)
        let room = "Gifs \(run)"
        let roomId = try await yara.createRoom(named: room, invite: [mine.userId])
        try await yara.send("show me how it turns", to: roomId)

        app.launchArguments += ["--giphy-stand-in"]
        signIn(lab, me, "xan-secret-1")
        accept(room, saying: "show me how it turns")
        let composer = element("composer")

        // Three tabs now, emoji first; nothing is asked before the GIFs' tab is opened.
        tap(element("emoji-button"), until: element("tab-GIFs"), "the GIFs' tab, in a build with a key")
        XCTAssertLessThan(element("tab-Emoji").frame.minX, element("tab-GIFs").frame.minX)
        XCTAssertLessThan(element("tab-GIFs").frame.minX, element("tab-Stickers").frame.minX)
        element("tab-GIFs").tap()
        // What is much used, until something is sought.
        let muchUsed = app.buttons.matching(NSPredicate(format: "identifier == 'gif' AND label == 'Much Used'")).firstMatch
        XCTAssertTrue(muchUsed.waitForExistence(timeout: 30), "what is much used right now")
        XCTAssertTrue(app.staticTexts["Powered by GIPHY"].exists, "Giphy's name where its pictures are offered")
        shot("gifs")
        write("nothing", in: "gif-search")
        XCTAssertTrue(app.staticTexts["Giphy has nothing by that name."].waitForExistence(timeout: 30), "nothing found, said so")
        let field = element("gif-search")
        // Its cross empties it and keeps the keyboard: what is much used again.
        let clear = app.buttons["gif-search-clear"]
        XCTAssertTrue(clear.exists, "the cross that empties the search")
        clear.tap()
        XCTAssertTrue(muchUsed.waitForExistence(timeout: 30), "what is much used, again")
        XCTAssertFalse(clear.exists, "no cross while the search is empty")
        XCTAssertEqual(field.value(forKey: "hasKeyboardFocus") as? Bool, true, "the keyboard kept")
        field.typeText("kiln")
        let found = app.buttons.matching(NSPredicate(format: "identifier == 'gif' AND label == 'Found kiln'")).firstMatch
        XCTAssertTrue(found.waitForExistence(timeout: 30), "what the search found")
        XCTAssertTrue(element("tab-GIFs").exists, "the picker stays with the keyboard")
        shot("gifs-found")
        // Chosen, it is fetched and lies ready above the box like a file; nothing is sent yet.
        found.tap()
        let ready = element("picked")
        XCTAssertTrue(ready.waitForExistence(timeout: 30), "the GIF, ready above the box")
        XCTAssertTrue(showing("Found kiln.gif").exists, "named after what it shows")
        XCTAssertTrue(element("tab-GIFs").waitForNonExistence(timeout: 10), "the picker gone")
        let before = try await yara.events(in: roomId).filter { ($0["content"] as? [String: Any])?["msgtype"] as? String == "m.image" }
        XCTAssertTrue(before.isEmpty, "not sent yet")
        composer.tap()
        composer.typeText("this is how")
        shot("gif-ready")
        app.buttons["send"].tap()
        try await eventually("the GIF at Yara, as a picture with its words") {
            try await yara.events(in: roomId).contains { event in
                let content = event["content"] as? [String: Any]
                let info = content?["info"] as? [String: Any]
                return content?["msgtype"] as? String == "m.image" && content?["body"] as? String == "this is how"
                    && content?["filename"] as? String == "Found kiln.gif" && info?["mimetype"] as? String == "image/gif"
                    && info?["w"] as? Int == 32 && info?["h"] as? Int == 24
            }
        }
        // And here it plays.
        let picture = element("media")
        XCTAssertTrue(picture.waitForExistence(timeout: 30), "the GIF in the conversation")
        try await pictureTurns(picture)
        shot("gif-sent")
    }

    /// Where the picker under the box stands, once it stands still: from its top down to the
    /// foot of the window. (XCTest gives its frame with the strip under the safe area one time
    /// and without it another, 34 points apart: its top is what moves.)
    private func rested(_ picker: XCUIElement) -> CGRect {
        var was = picker.frame
        for _ in 0..<20 {
            Thread.sleep(forTimeInterval: 0.3)
            let now = picker.frame
            if abs(now.minY - was.minY) < 0.5 { break }
            was = now
        }
        let foot = app.windows.firstMatch.frame.maxY
        return CGRect(x: was.minX, y: was.minY, width: was.width, height: foot - was.minY)
    }

    /// The picker under the box (ComposerPicker.swift, PickerSize.swift) opens tall: as tall
    /// as the keyboard was, and at least 45% of the window, as the keyboard's own GIF panel is.
    /// The handle on its top edge drags it taller, the box staying in
    /// sight and a strip of the conversation; let go, it rests there, and the next picker opens
    /// as tall, also after the app's look was changed. Dragged down, it rests as it opens, then
    /// lower; a little up, as it opens again. Pictures as it opens and dragged taller, on the
    /// GIFs, in light, dark and black (`picker-open-…`, `picker-high-…`).
    func testThePickerOpensTallAndKeepsTheHeightItIsDraggedTo() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "pia\(run)"
        let mine = try await lab.register(me, "pia-secret-1", signedIn: true)
        let quin = try await lab.register("quin\(run)", "quin-secret-1", signedIn: true)
        let room = "Tall picker \(run)"
        let roomId = try await quin.createRoom(named: room, invite: [mine.userId])
        try await quin.send("the glaze is ready", to: roomId)

        app.launchArguments += ["--giphy-stand-in"]
        signIn(lab, me, "pia-secret-1")
        accept(room, saying: "the glaze is ready")
        let window = app.windows.firstMatch.frame
        // The keyboard up once for the box, where the simulator shows one: the app keeps how
        // high it stands, for the picker to open as tall.
        element("composer").tap()
        var keyboard: CGFloat = 0
        if app.keyboards.firstMatch.waitForExistence(timeout: 10) {
            try await Task.sleep(for: .milliseconds(1500))
            keyboard = app.keyboards.firstMatch.frame.height
        }

        tap(element("emoji-button"), until: element("picker-handle"), "the picker under the box")
        let picker = element("picker")
        let opened = rested(picker)
        XCTAssertGreaterThanOrEqual(opened.height, 0.45 * window.height - 2, "it opens \(opened.height) high, at least 45% of the window, \(window.height)")
        // (The keyboard's frame reaches over the bar at the screen's foot, the picker's not.)
        if keyboard > 200 {
            XCTAssertGreaterThanOrEqual(opened.height, keyboard - 40, "it opens \(opened.height) high, as the keyboard, \(keyboard)")
        }
        let bar = app.navigationBars.firstMatch.frame
        XCTAssertGreaterThanOrEqual(element("composer").frame.minY - bar.maxY, 0.25 * (opened.maxY - bar.maxY) - 2,
                                    "a quarter of the conversation in sight over the box")
        element("tab-GIFs").tap()
        let muchUsed = app.buttons.matching(NSPredicate(format: "identifier == 'gif' AND label == 'Much Used'")).firstMatch
        XCTAssertTrue(muchUsed.waitForExistence(timeout: 30), "the GIFs")

        // Dragged up by its handle, held a moment before it is let go (no flick): taller, the
        // box and a strip of the conversation in sight.
        let handle = element("picker-handle")
        XCTAssertEqual(handle.label, "Resize", "the handle's name, for VoiceOver")
        let drag = { (by: CGFloat) in
            let from = handle.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5))
            from.press(forDuration: 0.1, thenDragTo: from.withOffset(CGVector(dx: 0, dy: by)),
                       withVelocity: .slow, thenHoldForDuration: 0.4)
        }
        drag(-0.3 * window.height)
        let high = rested(picker)
        XCTAssertGreaterThan(high.height, opened.height + 0.1 * window.height, "dragged up, \(high.height) taller than \(opened.height)")
        let box = element("composer").frame
        XCTAssertLessThanOrEqual(box.maxY, high.minY + 1, "the box \(box) over the picker \(high)")
        XCTAssertGreaterThanOrEqual(box.minY - bar.maxY, 30, "a strip of the conversation in sight under the bar")

        // Put away with its button, and opened again: as tall as it was left.
        tap(element("emoji-button"), until: element("composer"), "the picker put away")
        XCTAssertTrue(handle.waitForNonExistence(timeout: 10), "the picker gone")
        tap(element("emoji-button"), until: handle, "the picker again")
        XCTAssertEqual(rested(picker).height, high.height, accuracy: 2, "opened again as tall")
        // In each look, by way of the settings: as tall each time.
        let row = app.buttons["room \(room)"]
        inEachLook("picker-high", away: { self.back() }, again: {
            self.touch(row, until: self.element("emoji-button"), "the conversation of \(room)")
            self.tap(self.element("emoji-button"), until: handle, "the picker, in this look")
            XCTAssertEqual(self.rested(picker).height, high.height, accuracy: 2, "as tall in this look")
        })

        // Dragged down: back to as it opens, and lower; up a little, as it opens again.
        // (VoiceOver's "Larger" and "Smaller" go the same way, from stop to stop; XCTest has
        // no way to ask for an element's actions.)
        drag(high.height - opened.height)
        XCTAssertEqual(rested(picker).height, opened.height, accuracy: 2, "down: as it opens")
        inEachLook("picker-open", away: { self.back() }, again: {
            self.touch(row, until: self.element("emoji-button"), "the conversation of \(room)")
            self.tap(self.element("emoji-button"), until: handle, "the picker, in this look")
        })
        drag(0.2 * window.height)
        let low = rested(picker)
        XCTAssertLessThan(low.height, opened.height - 1, "down again: \(low.height)")
        XCTAssertGreaterThanOrEqual(low.height, 0.3 * window.height - 2, "at least 30% of the window: \(low.height)")
        drag(-0.1 * window.height)
        XCTAssertEqual(rested(picker).height, opened.height, accuracy: 2, "up a little: as it opens")
    }

    /// A picture that moves plays where it stands in the conversation: not its first
    /// picture alone.
    func testAPictureThatMovesPlays() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "zef\(run)"
        let mine = try await lab.register(me, "zef-secret-1", signedIn: true)
        let abe = try await lab.register("abe\(run)", "abe-secret-1", signedIn: true)
        let room = "Turning \(run)"
        let roomId = try await abe.createRoom(named: room, invite: [mine.userId])
        try await abe.send("watch the wheel", to: roomId)
        // Two pictures of one colour each, a fifth of a second apart: red, then blue.
        try await abe.sendFile(turningGif, named: "turning.gif", mime: "image/gif", as: "m.image", to: roomId)

        signIn(lab, me, "zef-secret-1")
        accept(room, saying: "watch the wheel")
        let picture = element("media")
        XCTAssertTrue(picture.waitForExistence(timeout: 30), "the GIF in the conversation")
        try await pictureTurns(picture)
        shot("gif-playing")
        // A picture that stands still is left as it is.
        try await abe.sendFile(pngOf(.systemGreen), named: "still.png", mime: "image/png", as: "m.image", to: roomId)
        let pictures = app.descendants(matching: .any).matching(identifier: "media")
        try await eventually("the second picture") { pictures.count == 2 }
        let still = pictures.element(boundBy: 1).frame
        // (Its place is grey for a moment, until it has been fetched.)
        try await eventually("the second picture, fetched") {
            let seen = colour(at: CGPoint(x: still.midX, y: still.midY))
            return seen.green > seen.red + 40
        }
        for _ in 0..<6 {
            let seen = colour(at: CGPoint(x: still.midX, y: still.midY))
            XCTAssertTrue(seen.green > seen.red + 40 && seen.green > seen.blue + 40, "the still picture, green as it is: \(seen)")
            try await Task.sleep(for: .milliseconds(300))
        }
    }

    /// One sticker twice, with a different one between them whose name already ends in a number.
    func testTakingOutTheLastStickerLeavesTheFirstInPlace() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "rue\(run)"
        let mine = try await lab.register(me, "rue-secret-1", signedIn: true)
        let sol = try await lab.register("sol\(run)", "sol-secret-1", signedIn: true)
        let room = "Letters \(run)"
        let roomId = try await sol.createRoom(named: room, invite: [mine.userId])
        let first = try await sol.uploadMedia(pngOf(.systemBlue), mime: "image/png", named: "a.png")
        let middle = try await sol.uploadMedia(pngOf(.systemOrange), mime: "image/png", named: "b.png")
        let variant = "a\u{AD} \u{200B}\u{FEFF}(1)"
        try await sol.setState("im.ponies.room_emotes", [
            "pack": ["display_name": "Letters"],
            "images": [
                "blue": ["url": first, "body": "A"],
                "orange": ["url": middle, "body": "A (1)"],
                "variant": ["url": first, "body": variant],
            ],
        ], in: roomId)
        try await sol.send("which letter?", to: roomId)
        signIn(lab, me, "rue-secret-1")
        accept(room, saying: "which letter?")

        func pick(_ name: String) {
            let tab = element("tab-Stickers")
            tap(element("emoji-button"), until: tab, "the picker's tabs")
            tab.tap()
            let sticker = app.buttons.matching(NSPredicate(format: "identifier == 'sticker' AND label == %@", name)).firstMatch
            XCTAssertTrue(sticker.waitForExistence(timeout: 30), name)
            sticker.tap()
            XCTAssertTrue(tab.waitForNonExistence(timeout: 10), "the picker gone")
        }
        // The label "Remove A (1)" changes hands as the queue grows and shrinks.
        var plain: XCUIElement { app.buttons["Remove A"] }
        var one: XCUIElement { app.buttons["Remove A (1)"] }
        let two = app.buttons["Remove A (1) (2)"]
        let three = app.buttons["Remove A (3)"]
        func threeInOrder(_ last: XCUIElement) {
            XCTAssertTrue(two.waitForExistence(timeout: 10))
            XCTAssertTrue(one.waitForExistence(timeout: 10))
            XCTAssertFalse(plain.exists)
            XCTAssertLessThan(one.frame.midX, two.frame.midX)
            if !last.isHittable { two.swipeLeft() }
            XCTAssertTrue(last.isHittable)
            XCTAssertLessThan(two.frame.midX, last.frame.midX)
        }
        func twoInOrder() {
            XCTAssertTrue(plain.waitForExistence(timeout: 10))
            XCTAssertTrue(one.waitForExistence(timeout: 10))
            XCTAssertFalse(two.exists || three.exists)
            XCTAssertLessThan(plain.frame.midX, one.frame.midX, "the first A stayed before A (1)")
        }
        pick("A")
        XCTAssertTrue(plain.waitForExistence(timeout: 10))
        pick("A (1)")
        XCTAssertTrue(one.waitForExistence(timeout: 10))
        XCTAssertTrue(plain.exists, "different names need no numbers")
        pick("A")
        threeInOrder(three)
        shot("picked-sticker-names")
        three.tap()
        twoInOrder()
        // The last two sound alike, though one has breaks in it that nobody sees.
        pick(variant)
        let alike = app.buttons["Remove a (1) (3)"]
        threeInOrder(alike)
        alike.tap()
        XCTAssertTrue(alike.waitForNonExistence(timeout: 10))
        twoInOrder()
        one.tap()
        XCTAssertTrue(one.waitForNonExistence(timeout: 10))
        XCTAssertTrue(plain.isHittable)
        plain.tap()
        XCTAssertTrue(element("picked-sticker").waitForNonExistence(timeout: 10))
    }

    /// The name of the first emoji the picker shows.
    private func firstEmoji() -> String {
        app.buttons.matching(identifier: "emoji").firstMatch.label
    }

    /// The names of the first `count` emoji the picker shows, in order.
    private func emojiOffered(_ count: Int) -> [String] {
        let shown = app.buttons.matching(identifier: "emoji")
        return (0..<min(count, shown.count)).map { shown.element(boundBy: $0).label }
    }

    /// A reaction under a message, by what it reads, such as "👍 1".
    private func reaction(_ label: String) -> XCUIElement {
        app.buttons.matching(NSPredicate(format: "identifier == 'reaction' AND label == %@", label)).firstMatch
    }
}

/// Two pictures of one colour each, 32 by 24, a fifth of a second apart: a GIF that turns
/// from red to blue and back (the one Android's tests send).
let turningGif = Data(base64Encoded: "R0lGODlhIAAYAIEAAMg8HgAAAAAAAAAAACH/C05FVFNDQVBFMi4wAwEAAAAh+QQAFAAAACwAAAAAIAAYAAAILwABCBxIsKDBgwgTKlzIsKHDhxAjSpxIsaLFixgzatzIsaPHjyBDihxJsqTJjQEBACH5BAEUAAEALAAAAAAgABgAgR48yAAAAAAAAAAAAAgvAAEIHEiwoMGDCBMqXMiwocOHECNKnEixosWLGDNq3Mixo8ePIEOKHEmypMmNAQEAOw==")!

/// A reaction event as "event key"; nil for any other.
private func pickerAnnotation(_ event: [String: Any]) -> String? {
    let relation = (event["content"] as? [String: Any])?["m.relates_to"] as? [String: Any] ?? [:]
    guard event["type"] as? String == "m.reaction", relation["rel_type"] as? String == "m.annotation",
          let target = relation["event_id"] as? String, let key = relation["key"] as? String else { return nil }
    return "\(target) \(key)"
}

/// 96 pixels square and clear, with a disc of `colour` 56 across in its middle: a sticker's
/// clear parts.
@MainActor private func clearDisc(_ colour: UIColor) -> Data {
    let format = UIGraphicsImageRendererFormat()
    format.scale = 1
    format.opaque = false
    return UIGraphicsImageRenderer(size: CGSize(width: 96, height: 96), format: format).pngData { context in
        colour.setFill()
        context.cgContext.fillEllipse(in: CGRect(x: 20, y: 20, width: 56, height: 56))
    }
}

private func pickerPart(_ text: String) -> String {
    text.addingPercentEncoding(withAllowedCharacters: .alphanumerics.union(CharacterSet(charactersIn: "-._~")))!
}

extension AppTest {
    /// Touches the box a message is written in at its far end, which puts the cursor there
    /// (and brings the keyboard); or puts the cursor at the start of what it holds. Either
    /// way it waits until the cursor stands there: iOS moves it a moment after the touch, once
    /// it knows that no second touch follows, and what a test types right away goes where the
    /// cursor stood before.
    ///
    /// For the start a touch on the first letters is not to be relied on. Seen in recordings
    /// (2026-11-22): the cursor at the start for a moment, then back at the end, where it
    /// stood just after "tea" was typed, and iOS's menu of Paste, Select and Select All, as
    /// for a touch on the cursor itself; in every touch of some runs and in none of others.
    /// Likely why: in a word this short the start is little more than 20 points from the
    /// cursor at its end, and iOS takes a touch that near for one on the cursor (Inter at 15
    /// makes "tea" some 4 points narrower than SF at 17 did, and it happened more often; it
    /// was seen with SF too, two runs in five). A long press there did the same, with SF as
    /// well. So it moves the cursor as a person does who wants it somewhere exact: the
    /// keyboard's space bar held until the keyboard turns into a trackpad, and drawn to the
    /// far left, which takes the cursor to the start of a box of one line. A touch is tried
    /// first, then that. It looks whether the cursor went there, by a letter typed and taken
    /// away again. The first word is to be one a dictionary knows: a touch on a word iOS
    /// takes for misspelt selects it, to offer others.
    func composerCursor(toEnd: Bool) {
        let composer = element("composer")
        if toEnd {
            composer.coordinate(withNormalizedOffset: CGVector(dx: 0.97, dy: 0.5)).tap()
            Thread.sleep(forTimeInterval: 0.8)
            return
        }
        let held = composer.value as? String ?? ""
        // The first line's middle: the box's own, while it holds one line; some 11 points down
        // from the first line's top where it holds more, as a line of its typeface is some 22
        // high, and that 12 under the top of the box's view.
        let line = min(composer.frame.height / 2, 12 + 11)
        for attempt in 0..<4 {
            if attempt == 0 {
                composer.coordinate(withNormalizedOffset: .zero).withOffset(CGVector(dx: 8, dy: line)).tap()
            } else {
                // (The keyboard is up: the box has it.)
                let space = app.keyboards.keys["space"]
                let window = app.windows.firstMatch
                if space.waitForExistence(timeout: 5) {
                    let farLeft = window.coordinate(withNormalizedOffset: CGVector(dx: 0.02, dy: 0.5))
                        .withOffset(CGVector(dx: 0, dy: space.frame.midY - window.frame.midY))
                    space.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5)).press(forDuration: 1.2, thenDragTo: farLeft)
                }
            }
            Thread.sleep(forTimeInterval: 0.8)
            composer.typeText("x")
            let now = composer.value as? String ?? ""
            composer.typeText(XCUIKeyboardKey.delete.rawValue)
            XCTAssertEqual(composer.value as? String ?? "", held, "the box as it was, the letter taken away again")
            if now == "x" + held {
                XCTContext.runActivity(named: "the cursor at the start after \(attempt + 1) attempt(s)") { _ in }
                return
            }
        }
        XCTFail("the cursor did not go to the start of the box in four attempts")
    }

    /// Waits until the picture at `element` was seen red and seen blue: it moves.
    func pictureTurns(_ element: XCUIElement) async throws {
        var seen: Set<String> = []
        try await eventually("the picture, red and blue by turns (seen so far: \(seen))", seconds: 40) {
            let frame = element.frame
            let colour = self.colour(at: CGPoint(x: frame.midX, y: frame.midY))
            if colour.red > 150 && colour.blue < 100 { seen.insert("red") }
            if colour.blue > 150 && colour.red < 100 { seen.insert("blue") }
            return seen.count == 2
        }
    }

    /// Chooses the newest photo of the library in iOS's own picker, opened by a touch on
    /// `button`: one that takes a single picture, and goes by itself once it has it.
    func chooseLibraryPhoto(after button: XCUIElement) {
        let photo = app.images.matching(identifier: "PXGGridLayout-Info").firstMatch
        tap(button, until: photo, "the photos of the library")
        photo.tap()
        XCTAssertTrue(photo.waitForNonExistence(timeout: 30), "the picker gone with the photo")
    }

    /// Whether something of about `colour` shows in `frame` of the screen: looked for along
    /// its level middle and two lines beside that, in one picture of the screen, a point
    /// every two. `places` is in how many of those it must be found: more than one for
    /// something wider than a cursor, which has the theme's colour too.
    func showsColour(_ colour: UIColor, in frame: CGRect, places: Int = 1) -> Bool {
        var (red, green, blue): (CGFloat, CGFloat, CGFloat) = (0, 0, 0)
        colour.getRed(&red, green: &green, blue: &blue, alpha: nil)
        let screen = XCUIScreen.main.screenshot().image
        var found = 0
        for line in [0.5, 0.35, 0.65] {
            var x = frame.minX + 1
            while x < frame.maxX {
                let seen = self.colour(at: CGPoint(x: x, y: frame.minY + frame.height * line), in: screen)
                if abs(seen.red - Int(red * 255)) < 40, abs(seen.green - Int(green * 255)) < 40, abs(seen.blue - Int(blue * 255)) < 40 {
                    found += 1
                    if found >= places { return true }
                }
                x += 2
            }
        }
        return false
    }

    /// Waits until the box a message is written in holds `text`; where it never does, says
    /// what it holds instead.
    func composerHolds(_ text: String, _ what: String, seconds: TimeInterval = 20) {
        let composer = element("composer")
        let until = Date().addingTimeInterval(seconds)
        while Date() < until, composer.value as? String != text { Thread.sleep(forTimeInterval: 0.3) }
        XCTAssertEqual(composer.value as? String, text, what)
    }
}

extension Someone {
    /// What the account keeps at the server under `type`; nil where it keeps nothing there.
    func accountData(_ type: String) async -> [String: Any]? {
        try? await lab.call("GET", "/_matrix/client/v3/user/\(pickerPart(userId))/account_data/\(pickerPart(type))", token: token)
    }

    /// Has the account keep `content` under `type`.
    func setAccountData(_ type: String, _ content: [String: Any]) async throws {
        _ = try await lab.call("PUT", "/_matrix/client/v3/user/\(pickerPart(userId))/account_data/\(pickerPart(type))", content, token: token)
    }

    /// The packs of the room this account keeps its own emoji and stickers in, as another app
    /// reads them: those that are on for every room.
    func ownPacks() async -> [[String: Any]] {
        var packs: [[String: Any]] = []
        let rooms = await accountData("m.image_pack.rooms")?["rooms"] as? [String: [String: Any]] ?? [:]
        for (room, keys) in rooms where await state(of: room, "m.room.create")?["type"] as? String == "net.oele.smaltino.own_emoji" {
            for key in keys.keys.sorted() {
                if let pack = await state(of: room, "m.room.image_pack", key) { packs.append(pack) }
            }
        }
        return packs
    }

    /// Uploads a file, and gives its address at the server (mxc://…).
    func uploadMedia(_ bytes: Data, mime: String, named name: String = "file") async throws -> String {
        let uploaded = try await lab.bytes("POST", "/_matrix/media/v3/upload?filename=\(pickerPart(name))", bytes, type: mime, token: token)
        return (try JSONSerialization.jsonObject(with: uploaded) as? [String: Any])?["content_uri"] as! String
    }
}
