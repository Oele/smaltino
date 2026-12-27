import XCTest

/// The emoji are called by their names in the app's language, as Unicode's CLDR has them
/// (EmojiPicker.swift, `Emojis.names`): in the picker, what VoiceOver reads of each, where a
/// search finds them by those names, by the words they are known by, and by their English
/// names and words as well; and in who reacted, where an emoji in a skin tone is called by its
/// tone too. In Dutch, chosen in the settings, then in English again, as it always was: its
/// search with English words, Dutch ones finding nothing. As Android's EmojiWordsTest and the
/// web's chat.spec.ts have it.
final class EmojiWordsTests: RoomTest {
    func testEmojiAreNamedAndFoundInTheAppsLanguageAndByTheirEnglishNamesToo() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "ria\(run)"
        let mine = try await lab.register(me, "ria-secret-1", signedIn: true)
        let sol = try await lab.register("sol\(run)", "sol-secret-1", signedIn: true)
        let room = "Glazuur \(run)"
        let roomId = try await sol.createRoom(named: room, invite: [mine.userId])
        let said = try await sol.send("het seladon is mooi geworden", to: roomId)
        // Sol's reaction in a skin tone, from another app.
        try await sol.react(to: said, with: "👍🏽", in: roomId)

        signIn(lab, me, "ria-secret-1")
        accept(room, saying: "het seladon is mooi geworden")
        choose("nl", back: room)
        let message = message("het seladon is mooi geworden")

        // Each emoji by its Dutch name: what VoiceOver reads.
        press(message, until: element("react-more"), "the way to more reactions")
        tap(element("react-more"), until: element("emoji-search"), "every emoji, to pick from")
        XCTAssertTrue(app.buttons["grijnzend gezicht"].firstMatch.waitForExistence(timeout: 30), "the emoji, by their Dutch names")
        XCTAssertFalse(app.buttons["grinning face"].exists, "no English names")
        shot("emoji-words-picker-nl")
        // Found by its Dutch name, by a word it is known by in Dutch, and by its English name
        // and an English word; a word without its accents finds a name with them.
        for sought in ["duim", "leuk", "thumbs", "good"] {
            seek(sought)
            XCTAssertTrue(app.buttons["duim omhoog"].waitForExistence(timeout: 15), "the thumbs up, found by \"\(sought)\"")
        }
        seek("pinguin")
        XCTAssertTrue(app.buttons["pinguïn"].waitForExistence(timeout: 15), "the penguin, found without the accent")
        seek("duim")
        XCTAssertTrue(app.buttons["duim omhoog"].waitForExistence(timeout: 15), "the thumbs up")
        shot("emoji-words-found-nl")
        app.buttons["duim omhoog"].tap()
        XCTAssertTrue(reaction("👍 1").waitForExistence(timeout: 30), "the thumbs up under the message")

        // Who reacted: by the reactions' Dutch names, the one in a skin tone with its tone.
        try await reactionsAre(["duim omhoog", "duim omhoog: getinte huidskleur"], not: "thumbs up")
        shot("emoji-words-reactions-nl")
        element("reactions-close").tap()

        // English again: the names as they always were, the tone in English; Dutch words find
        // nothing, English ones do.
        choose("device", back: room)
        try await reactionsAre(["thumbs up", "thumbs up: medium skin tone"], not: "duim")
        element("reactions-close").tap()
        press(message, until: element("react-more"), "the way to more reactions")
        tap(element("react-more"), until: element("emoji-search"), "every emoji, to pick from")
        XCTAssertTrue(app.buttons["grinning face"].firstMatch.waitForExistence(timeout: 30), "the emoji, by their English names")
        seek("duim")
        XCTAssertTrue(app.staticTexts["No emoji by that name."].waitForExistence(timeout: 15), "nothing found by a Dutch word")
        for sought in ["thumbs", "good"] {
            seek(sought)
            XCTAssertTrue(app.buttons["thumbs up"].waitForExistence(timeout: 15), "the thumbs up, found by \"\(sought)\"")
        }
    }

    /// Chooses the language `code` in the settings ("device": as the device has it), from the
    /// conversation of `room`, and goes back into it.
    private func choose(_ code: String, back room: String) {
        back()
        openSettings("language")
        reach(element("language-\(code)"), "the languages")
        element("language-\(code)").tap()
        closeAccount()
        tap(app.buttons["room \(room)"], until: element("composer"), "the conversation again")
    }

    /// Opens who reacted, from the thumbs up under the message, and waits for a row for each
    /// of `names`, and none with `other` in it.
    private func reactionsAre(_ names: [String], not other: String) async throws {
        let rows = app.buttons.matching(identifier: "reacted")
        press(reaction("👍 1"), until: rows.firstMatch, "who reacted")
        try await eventually("a row for each of \(names), not \(rows.allElementsBoundByIndex.map(\.label))", seconds: 30) {
            let labels = rows.allElementsBoundByIndex.map(\.label)
            return names.allSatisfy { name in labels.contains { $0.contains("\(name)") && (name.contains(":") || !$0.contains("\(name):")) } }
                && !labels.contains { $0.contains(other) }
        }
    }

    /// Searches the emoji for `words` alone: the search's cross empties what was written before.
    private func seek(_ words: String) {
        let clear = app.buttons["emoji-search-clear"]
        if clear.exists {
            clear.tap()
            XCTAssertTrue(clear.waitForNonExistence(timeout: 10), "the search emptied")
        }
        write(words, in: "emoji-search")
    }

    /// A reaction under a message, by what it reads, such as "👍 1".
    private func reaction(_ label: String) -> XCUIElement {
        app.buttons.matching(NSPredicate(format: "identifier == 'reaction' AND label == %@", label)).firstMatch
    }
}
