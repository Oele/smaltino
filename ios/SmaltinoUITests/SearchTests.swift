import XCTest

/// Finding conversations by their name and messages by what they say, in one conversation
/// and in all of them: an encrypted room, which this device searches, and one that is not,
/// which the server searches. As Android's SearchTest.
final class SearchTests: AppTest {
    /// A long message that says what is searched for only near its end.
    private static let story = String(repeating: "The pots went in early and came out late, ", count: 10)
        + "and in the last firing the manganese ran."

    /// Whether something was typed in the search's box before, in this test.
    private var sought = false

    func testSearchingAConversationAndAllOfThem() async throws {
        let lab = try Lab()
        // (With a mark of this test's own: `Lab.run` is one for all the tests of a run, and
        // another class has a Hal and a Gus too.)
        let run = Lab.run + "sa"
        let me = "gus\(run)"
        try await lab.register(me, "gus-secret-1")
        try await lab.register("hal\(run)", "hal-secret-1")
        let hal = try await Peer.signIn(lab, "hal\(run)", "hal-secret-1")
        let ida = try await lab.register("ida\(run)", "ida-secret-1", signedIn: true)
        let myId = "@\(me):\(ida.userId.split(separator: ":", maxSplits: 1)[1])"
        let (studio, notices) = ("Studio \(run)", "Notices \(run)")

        // A room that is not encrypted, filled before Gus is in it: only the server has it.
        let noticesId = try await ida.createRoom(named: notices, invite: [])
        try await ida.send("The cobalt arrived on Monday", to: noticesId)
        // Far more than is at hand when the room is opened: the find lies a long way back.
        for n in 1...120 { try await ida.send("crate \(n) is unpacked", to: noticesId) }

        signIn(lab, me, "gus-secret-1")
        XCTAssertTrue(showing("No conversations yet.").waitForExistence(timeout: 60), "an empty room list")

        // An encrypted room, with Gus in it while it fills: his device holds what is said.
        let studioId = try await hal.client.createRoom(name: studio, invite: [myId], encrypted: true, space: nil)
        accept(studio, until: element("composer"))
        let said = try await hal.client.openTimeline(roomId: studioId, listener: Quiet())
        try await said.sendText(text: "The kiln is free on Friday")
        try await said.sendText(text: Self.story)
        for n in 1...30 { try await said.sendText(text: "shelf \(n) is full") }
        XCTAssertTrue(message("shelf 30 is full").waitForExistence(timeout: 120), "the last of Hal's messages")
        back(to: app.buttons["search-open"])

        try await ida.invite(myId, to: noticesId)
        accept(notices, until: message("crate 120 is unpacked"))

        // In this conversation: the server searches, all of the room's history, for every
        // word in any order, in capitals or not.
        tap(app.buttons["room-search"], until: element("search"), "the search of this conversation")
        // What the server found comes a page at a time: the rest is asked for under it.
        seek("unpacked")
        let status = app.staticTexts["search-status"]
        XCTAssertTrue(app.staticTexts.matching(NSPredicate(format: "identifier == 'search-status' AND label ENDSWITH ', and more'"))
            .firstMatch.waitForExistence(timeout: 30), "more finds than a page of them")
        let first = status.label
        let rest = app.buttons["search-more"]
        for _ in 0..<20 where !rest.exists { app.swipeUp(velocity: .fast) }
        rest.tap()
        try await eventually("the next page of what the server found") {
            status.label != first && status.label.first?.isNumber == true
        }
        XCTAssertGreaterThan(Int(status.label.prefix { $0.isNumber }) ?? 0, Int(first.prefix { $0.isNumber }) ?? 0,
                             "more messages than before: \(first), then \(status.label)")

        seek("monday COBALT")
        let cobalt = hit("The cobalt arrived on Monday")
        XCTAssertTrue(cobalt.waitForExistence(timeout: 30), "what the server found")
        says("1 message", "one message found")
        XCTAssertEqual(element("searched").label, "The server searched all of this room's history.")
        XCTAssertFalse(cobalt.label.contains(notices), "one room is searched: its name is not said with each find")
        // Beside the words, only what the server applies itself can be asked: who said it
        // always, when only of a server that says it takes that.
        let features = try await lab.call("GET", "/_matrix/client/versions")["unstable_features"] as? [String: Any]
        XCTAssertTrue(element("search-from").exists, "from whom can always be asked")
        XCTAssertEqual(element("search-when").exists, features?["net.oele.search_filters"] as? Bool == true,
                       "when can be asked where the server takes it, and nowhere else")
        shot("search")

        // A touch leads to the message: the room is opened at it, far back as it is. There
        // is no writing from there, and one touch leads back to the latest.
        cobalt.tap()
        let toLatest = app.buttons["to-latest"]
        XCTAssertTrue(toLatest.waitForExistence(timeout: 60), "the way back to the latest")
        let found = message("The cobalt arrived on Monday")
        XCTAssertTrue(found.waitForExistence(timeout: 30), "the found message in its part of the conversation")
        try await eventually("the found message in sight") { found.isHittable }
        shot("found-marked")
        XCTAssertTrue(element("looking").waitForNonExistence(timeout: 30), "no longer said to be looked for once it is there")
        XCTAssertTrue(showing("You are looking at older messages.").exists, "said to be an older part")
        XCTAssertFalse(message("crate 120 is unpacked").exists, "the latest is not there")
        XCTAssertFalse(element("composer").exists, "no writing from an older part of the room")
        shot("found")
        // Further down from there, what was said next comes in as the reader moves: more
        // than the room was opened with, and not its latest at once.
        for _ in 0..<4 { app.swipeUp() }
        let later = app.descendants(matching: .any).matching(NSPredicate(
            format: "identifier == 'message' AND label MATCHES %@", "(?s).*crate (3[1-9]|[4-9][0-9]) is unpacked.*")).firstMatch
        XCTAssertTrue(later.waitForExistence(timeout: 30), "what was said later, fetched as the reader moves down")
        XCTAssertTrue(toLatest.exists, "still an older part of the room")
        XCTAssertFalse(message("crate 120 is unpacked").exists, "and not its latest")
        shot("found-further")
        toLatest.tap()
        XCTAssertTrue(element("composer").waitForExistence(timeout: 30), "the conversation as it goes on")
        XCTAssertTrue(message("crate 120 is unpacked").waitForExistence(timeout: 30), "its latest message")

        // The way back from the room a find led to is the search, as it was.
        back(to: cobalt)
        XCTAssertEqual(element("search").value as? String, "monday COBALT", "what was typed is still there")

        // Gone to once more, and read on from there to the end: at the latest message, the
        // room as it goes on takes over, with the box to write in.
        cobalt.tap()
        XCTAssertTrue(toLatest.waitForExistence(timeout: 60), "the older part of the room, again")
        XCTAssertTrue(element("looking").waitForNonExistence(timeout: 30), "the message found again")
        for _ in 0..<40 where !element("composer").exists { app.swipeUp(velocity: .fast) }
        XCTAssertTrue(element("composer").waitForExistence(timeout: 30), "the conversation as it goes on, at the end of the older part")
        XCTAssertTrue(message("crate 120 is unpacked").waitForExistence(timeout: 30), "its latest message")
        XCTAssertFalse(toLatest.exists, "no longer an older part")

        // From the search the way back leads to the conversation it was opened in; from
        // that, to the rooms.
        back(to: cobalt)
        back(to: element("composer"))
        back(to: app.buttons["search-open"])
        XCTAssertFalse(app.searchFields.firstMatch.exists, "no field of the list's own to find a room in")

        // From the room list the search is of all conversations, and begins with them by
        // name: none is called that, and its messages are the other tab. This device finds
        // what it holds of the encrypted room; who searched what is said under it.
        tap(app.buttons["search-open"], until: element("search"), "the search of everything")
        seek("kiln")
        says("No conversation by that name.", "no conversation called that")
        choose(tab: "Messages")
        let kiln = hit("The kiln is free on Friday")
        XCTAssertTrue(kiln.waitForExistence(timeout: 30), "what this device found")
        XCTAssertTrue(kiln.label.contains(studio), "the room a find is in is said with it")
        let searched = element("searched").label
        XCTAssertTrue(searched.contains("The server searched all the history of the 1 conversation it can read."), searched)
        XCTAssertTrue(searched.contains("This device searched the 1 encrypted conversation"), searched)
        shot("search-all")
        // Of a long message, what is shown is where it says it, not cut off before.
        seek("manganese")
        let long = hit("the last firing the manganese ran.")
        XCTAssertTrue(long.waitForExistence(timeout: 30), "the long message, where it says it")
        XCTAssertTrue(long.label.contains("…") && long.label.count < Self.story.count, "an excerpt, not all of it: \(long.label)")
        shot("search-long")

        // The find leads into its room, which has it at hand: the conversation as it goes
        // on, with the box to write in, and the message in sight. The way back leads to the
        // search, with its find still there.
        seek("kiln")
        XCTAssertTrue(kiln.waitForExistence(timeout: 30), "what this device found, again")
        kiln.tap()
        XCTAssertTrue(element("composer").waitForExistence(timeout: 30), "the conversation it is in")
        let there = message("The kiln is free on Friday")
        XCTAssertTrue(there.waitForExistence(timeout: 30), "the found message in it")
        try await eventually("the found message in sight") { there.isHittable }
        XCTAssertTrue(app.navigationBars[studio].exists, "the room's name over it")
        shot("found-at-hand")
        back(to: kiln)

        // Chats: the conversations whose name has what is typed; a touch opens one. The
        // list of rooms is whole afterwards, not narrowed down to that name.
        seek("stud")
        choose(tab: "Chats")
        let chat = app.buttons["chat \(studio)"]
        XCTAssertTrue(chat.waitForExistence(timeout: 30), "the studio by its name")
        XCTAssertFalse(app.buttons["chat \(notices)"].exists, "and no room by another name")
        shot("search-chats")
        chat.tap()
        XCTAssertTrue(message("shelf 30 is full").waitForExistence(timeout: 30), "the studio opened")
        back(to: chat)
        back(to: app.buttons["search-open"])
        XCTAssertTrue(app.buttons["room \(notices)"].exists, "the room list, whole")
        XCTAssertTrue(app.buttons["room \(studio)"].exists, "the room list, whole")
    }

    func testFromMeFiltersMessagesWhileLookingForAPerson() async throws {
        let lab = try Lab()
        let name = "oelmine" + Lab.run
        let me = try await lab.register(name, "mine-secret-1", signedIn: true)
        let displayName = "Azurite " + Lab.run
        _ = try await lab.call("PUT", "/_matrix/client/v3/profile/\(me.userId)/displayname", ["displayname": displayName], token: me.token)
        let other = try await lab.register("oelother" + Lab.run, "other-secret-1", signedIn: true)
        let room = "Pigments " + Lab.run
        let roomId = try await me.createRoom(named: room, invite: [other.userId])
        try await other.join(roomId)
        try await me.send("My pigment is ochre", to: roomId)
        try await other.send("The other pigment is cobalt", to: roomId)

        signIn(lab, name, "mine-secret-1")
        let roomRow = app.buttons["room \(room)"]
        XCTAssertTrue(roomRow.waitForExistence(timeout: 60))
        tap(roomRow, until: app.buttons["room-search"], "open the conversation")
        tap(app.buttons["room-search"], until: element("search"), "open message search")
        seek("pigment")
        says("2 messages", "both senders")

        let from = element("search-from")
        let fromMe = app.buttons["search-from-me"]
        tap(from, until: fromMe, "the current account is offered immediately")
        XCTAssertEqual(fromMe.label, "From me")
        XCTAssertFalse(element("pick \(displayName)").exists, "no search results before typing")
        write("zUrIt", in: "people")
        XCTAssertTrue(fromMe.isHittable, "the shortcut is still available while typing a name")
        let meByName = found(displayName)
        shot("search-from-me-choice")
        meByName.tap()
        says("1 message", "only my message")
        XCTAssertTrue(chip("search-from", says: "From me").exists)
        XCTAssertTrue(hit("My pigment is ochre").exists)
        XCTAssertFalse(hit("The other pigment is cobalt").exists)
        shot("search-from-me")

        tap(from, until: fromMe, "reopen the sender filter")
        write("@OeLmInE", in: "people")
        XCTAssertTrue(found(displayName).exists, "a partial Matrix ID also finds the profile")
        fromMe.tap()
        says("1 message", "the shortcut applies the same sender")
        tap(from, until: fromMe, "look up the full address")
        write(me.userId + "\n", in: "people")
        XCTAssertTrue(found(displayName).exists)
        XCTAssertTrue(showing("Searching…").waitForNonExistence(timeout: 30))
        XCTAssertEqual(app.descendants(matching: .any).matching(identifier: "pick \(displayName)").count, 1,
                       "the exact server result and the local profile share a row")
        XCTAssertTrue(fromMe.isSelected)
        app.buttons["search-from-anyone"].tap()
        says("2 messages", "clearing the sender restores both results")
        XCTAssertTrue(chip("search-from", says: "From anyone").exists)
        XCTAssertTrue(hit("My pigment is ochre").exists)
        XCTAssertTrue(hit("The other pigment is cobalt").exists)
    }

    func testReturningToSearchMarksOnlyTheLastOpenedMessage() async throws {
        let lab = try Lab()
        let me = "clay" + Lab.run
        let author = try await lab.register(me, "clay-secret-1", signedIn: true)
        let room = "Firings " + Lab.run
        let roomId = try await author.createRoom(named: room, invite: [])
        for n in 1...32 {
            let colour = n <= 2 ? "cobalt" : "ochre"
            try await author.send("Firing \(n) is \(colour)", to: roomId)
        }

        signIn(lab, me, "clay-secret-1")
        let roomRow = app.buttons["room \(room)"]
        XCTAssertTrue(roomRow.waitForExistence(timeout: 60))
        tap(roomRow, until: app.buttons["room-search"], "open the conversation")
        tap(app.buttons["room-search"], until: element("search"), "open message search")
        seek("firing")
        says("32 messages", "all firing records")

        let first = hit("Firing 1 is cobalt")
        let second = hit("Firing 2 is cobalt")
        XCTAssertFalse(first.isHittable, "the oldest result starts off screen")
        for _ in 0..<12 where !first.isHittable { app.swipeUp() }
        XCTAssertTrue(first.isHittable)
        XCTAssertFalse(first.isSelected)
        first.tap()
        XCTAssertTrue(message("Firing 1 is cobalt").waitForExistence(timeout: 60))
        back(to: first)
        try await eventually("the opened result is marked and in view") { first.isHittable && first.isSelected }
        shot("search-last-opened")
        XCTAssertTrue(second.isHittable)
        XCTAssertFalse(second.isSelected)

        second.tap()
        XCTAssertTrue(message("Firing 2 is cobalt").waitForExistence(timeout: 60))
        back(to: second)
        try await eventually("the mark moved to the next opened result") { second.isHittable && second.isSelected }
        XCTAssertFalse(first.isSelected)

        seek("cobalt")
        says("2 messages", "the same two messages in a fresh search")
        XCTAssertFalse(first.isSelected)
        XCTAssertFalse(second.isSelected)
    }

    func testFiltersWhatIsTypedAsTheServerReadsItAndFurtherBack() async throws {
        let lab = try Lab()
        let run = Lab.run + "sb"
        let me = "ivo\(run)"
        try await lab.register(me, "ivo-secret-1")
        try await lab.register("jet\(run)", "jet-secret-1")
        try await lab.register("kim\(run)", "kim-secret-1")
        let jet = try await Peer.signIn(lab, "jet\(run)", "jet-secret-1")
        let kim = try await Peer.signIn(lab, "kim\(run)", "kim-secret-1")
        let server = jet.client.userId().split(separator: ":", maxSplits: 1)[1]
        let room = "Glazes \(run)"

        signIn(lab, me, "ivo-secret-1")
        XCTAssertTrue(showing("No conversations yet.").waitForExistence(timeout: 60), "an empty room list")

        // An encrypted room, searched on Ivo's device: a message of Jet's and one of Kim's,
        // both about the kiln's glaze, Kim's with a link.
        let roomId = try await jet.client.createRoom(name: room, invite: ["@\(me):\(server)", kim.client.userId()],
                                                     encrypted: true, space: nil)
        try await eventually("Kim to be in the room", seconds: 60) {
            (try? await kim.client.joinRoom(roomId: roomId)) != nil
        }
        accept(room, until: element("composer"))
        let jets = try await jet.client.openTimeline(roomId: roomId, listener: Quiet())
        try await jets.sendText(text: "the kiln glaze is ready")
        XCTAssertTrue(message("the kiln glaze is ready").waitForExistence(timeout: 60), "Jet's message")
        let kims = try await kim.client.openTimeline(roomId: roomId, listener: Quiet())
        try await kims.sendText(text: "kiln glaze notes at https://example.org/glaze")
        XCTAssertTrue(message("kiln glaze notes at").waitForExistence(timeout: 60), "Kim's message")

        tap(app.buttons["room-search"], until: element("search"), "the search of this conversation")
        seek("kiln glaze")
        says("2 messages", "both")

        // From whom: Jet.
        element("search-from").tap()
        write("@jet\(run):\(server)", in: "people")
        found("jet\(run)").tap()
        XCTAssertTrue(chip("search-from", says: "From jet\(run)").waitForExistence(timeout: 30), "the chip says whose")
        says("1 message", "only Jet's")
        shot("search-from")

        // What kind: links. Jet sent none; anyone did.
        choose("search-kind", "search-kind-links")
        says("No message says that.", "no link of Jet's")
        element("search-from").tap()
        let anyone = app.buttons["search-from-anyone"]
        XCTAssertTrue(anyone.waitForExistence(timeout: 30), "anyone, among whose it can be")
        anyone.tap()
        says("1 message", "Kim's link")
        XCTAssertTrue(hit("https://example.org/glaze").exists, "which is Kim's")

        // When: the year before this one does not have it (a year is one of the calendar);
        // this year and the last 7 days do.
        let thisYear = Calendar.current.component(.year, from: .now)
        choose("search-when", "search-year-before")
        XCTAssertTrue(chip("search-when", says: String(thisYear - 1)).waitForExistence(timeout: 30), "the chip says which year")
        says("No message says that.", "none the year before")
        choose("search-when", "search-year-this")
        says("1 message", "Kim's link this year")
        choose("search-when", "search-last-week")
        XCTAssertTrue(chip("search-when", says: "Last 7 days").waitForExistence(timeout: 30), "the chip says how long")
        says("1 message", "still Kim's link")
        shot("search-filters")
        choose("search-kind", "search-kind-any")
        says("2 messages", "both again")

        // Between two days: today alone has both, and so have yesterday to today. The first
        // day can be no later than the last, the last no earlier than the first and no later
        // than today (in the calendars of their date fields, DateField.swift).
        choose("search-when", "search-between")
        let between = app.buttons["search-days-go"]
        XCTAssertTrue(between.waitForExistence(timeout: 30), "the two days to choose")
        shot("search-days")
        between.tap()
        XCTAssertTrue(chip("search-when", says: "Any time").waitForNonExistence(timeout: 30), "the chip says the day")
        says("2 messages", "both were said today")
        let calendar = Calendar.current
        let today = Date.now
        let yesterday = calendar.date(byAdding: .day, value: -1, to: today)!
        let said = { (date: Date) in date.formatted(Date.FormatStyle(date: .abbreviated, time: .omitted).locale(Locale(identifier: "en"))) }
        choose("search-when", "search-between")
        XCTAssertTrue(between.waitForExistence(timeout: 30), "the two days to choose again")
        if calendar.component(.day, from: today) > 2 {
            // (Within this month, where the calendars open: not on its first two days, and
            // tomorrow only if it is in it too.)
            let before = calendar.date(byAdding: .day, value: -2, to: today)!
            let after = calendar.date(byAdding: .day, value: 1, to: today)!
            let tomorrow = calendar.isDate(after, equalTo: today, toGranularity: .month) ? [(after, false)] : []
            choosable(in: "search-days-from", [(today, true)] + tomorrow)
            chooseDay(yesterday, in: "search-days-from", shown: today)
            choosable(in: "search-days-to", [(before, false), (yesterday, true)] + tomorrow)
            choosable(in: "search-days-from", [(before, true), (today, true)])
        } else {
            chooseDay(yesterday, in: "search-days-from", shown: today)
        }
        shot("search-days-chosen")
        between.tap()
        XCTAssertTrue(chip("search-when", says: "\(said(yesterday)) – \(said(today))").waitForExistence(timeout: 30), "the chip says the two days")
        says("2 messages", "both were said between yesterday and today")

        // A filter alone, without words: the device searches what it holds for it. (With
        // no filter at all, it says that one will do.)
        choose("search-when", "search-any-time")
        seek("")
        says("Type 3 letters or more, or choose a filter.", "said that a filter will do")
        choose("search-kind", "search-kind-links")
        says("1 message", "Kim's link, without words")
        choose("search-kind", "search-kind-any")

        // What is typed, as the server reads it: a phrase, a word left out, either.
        seek("\"glaze is ready\"")
        says("1 message", "the phrase")
        seek("kiln -notes")
        says("1 message", "without the notes")
        XCTAssertTrue(hit("the kiln glaze is ready").exists, "which is Jet's")
        seek("ready or notes")
        says("2 messages", "either")

        // Further back: the device loads the rest of the conversation, which is all of it.
        let searched = element("searched")
        XCTAssertTrue(searched.label.hasPrefix("Searched on this device"), searched.label)
        app.buttons["search-further"].tap()
        try await eventually("all of the room's history searched", seconds: 60) {
            searched.label.contains("That is all of its history.")
        }
        XCTAssertTrue(app.buttons["search-further"].waitForNonExistence(timeout: 30), "no further back to go")
        says("2 messages", "and still both")
        shot("search-further")
    }

    /// Answering a message far back where it was found: the box comes in the banner's
    /// place, with the card of what is answered and the keyboard up for it, the message still
    /// in sight; the button in the corner leads to the latest. Sent, the answer is seen at the
    /// latest. Given up with nothing written, the banner is back; what was in the box before
    /// the jump keeps the box there. As Android's SearchTest and the web, and Element X.
    func testAMessageFoundFarBackIsAnsweredWhereItIs() async throws {
        let lab = try Lab()
        let run = Lab.run + "fa"
        let me = "lou\(run)"
        try await lab.register(me, "lou-secret-1")
        let max = try await lab.register("max\(run)", "max-secret-1", signedIn: true)
        let myId = "@\(me):\(max.userId.split(separator: ":", maxSplits: 1)[1])"
        let notes = "Glaze notes \(run)"
        // A room that is not encrypted, filled before Lou is in it: the find lies a long way back.
        let notesId = try await max.createRoom(named: notes, invite: [])
        try await max.send("The cobalt arrived on Monday", to: notesId)
        for n in 1...120 { try await max.send("crate \(n) is unpacked", to: notesId) }

        signIn(lab, me, "lou-secret-1")
        XCTAssertTrue(showing("No conversations yet.").waitForExistence(timeout: 60), "an empty room list")
        try await max.invite(myId, to: notesId)
        let latest = message("crate 120 is unpacked")
        accept(notes, until: latest)

        let composer = element("composer")
        let banner = app.buttons["to-latest"]
        let corner = app.buttons["jump-latest"]
        let found = message("The cobalt arrived on Monday")
        let cobalt = hit("The cobalt arrived on Monday")
        /// Whether the found message is wholly in sight: under the bar at the top, over what
        /// stands at the foot (the box, the banner, the keyboard).
        func inSight() -> Bool {
            guard found.exists else { return false }
            let place = found.frame
            let top = app.navigationBars.firstMatch.exists ? app.navigationBars.firstMatch.frame.maxY : 0
            let foot = [element("composer-box"), banner, app.keyboards.firstMatch].filter(\.exists).map(\.frame.minY).min() ?? app.frame.maxY
            return place.minY >= top - 1 && place.maxY <= foot + 1
        }
        /// Goes to the message from the search of the conversation: the room is opened at it,
        /// far back.
        func goBack() async throws {
            tap(app.buttons["room-search"], until: element("search"), "the search of this conversation")
            seek("monday COBALT")
            XCTAssertTrue(cobalt.waitForExistence(timeout: 30), "what the server found")
            cobalt.tap()
            XCTAssertTrue(found.waitForExistence(timeout: 60), "the found message in its part of the conversation")
            XCTAssertTrue(element("looking").waitForNonExistence(timeout: 30), "no longer looked for")
            try await eventually("the found message in sight") { inSight() }
            XCTAssertFalse(latest.exists, "the latest is not there")
        }
        /// From the part of the room around the message to the conversation the search was
        /// opened in.
        func backToTheConversation() {
            back(to: cobalt)
            back(to: composer)
        }
        /// "Reply", from what can be done with the message.
        func reply() {
            press(found, until: element("action-reply"), "what can be done with it")
            element("action-reply").tap()
            let card = element("drafting")
            XCTAssertTrue(card.waitForExistence(timeout: 10), "the card of what is answered")
            XCTAssertTrue(card.label.contains("The cobalt arrived on Monday"), card.label)
        }

        try await goBack()
        XCTAssertTrue(banner.waitForExistence(timeout: 30), "the banner with the way back")
        XCTAssertFalse(composer.exists, "no box under an older part")
        XCTAssertFalse(corner.exists, "no button in the corner beside the banner")

        // "Reply": the box in the banner's place, with the card, the keyboard up for it; still
        // the same part of the room, the message in sight, and the way to the latest in the corner.
        reply()
        XCTAssertTrue(banner.waitForNonExistence(timeout: 10), "the banner gone")
        XCTAssertTrue(app.keyboards.firstMatch.waitForExistence(timeout: 10), "the keyboard up for the box")
        try await eventually("the box with the keyboard") { composer.value(forKey: "hasKeyboardFocus") as? Bool == true }
        XCTAssertTrue(corner.waitForExistence(timeout: 10), "the way to the latest in the corner")
        try await eventually("the message in sight over the box and the keyboard") { inSight() }
        XCTAssertFalse(latest.exists, "the latest is not there")
        shot("older-answering")

        // Given up with nothing written: the banner again, and no box.
        element("draft-cancel").tap()
        XCTAssertTrue(banner.waitForExistence(timeout: 10), "the banner again")
        XCTAssertTrue(composer.waitForNonExistence(timeout: 10), "no box")
        XCTAssertTrue(corner.waitForNonExistence(timeout: 10), "no button in the corner")
        try await eventually("the message in sight") { inSight() }

        // Answered: sent, the conversation is at its latest, where the answer is with what it
        // answers; the box is there as ever.
        reply()
        try await eventually("the box with the keyboard") { composer.value(forKey: "hasKeyboardFocus") as? Bool == true }
        composer.typeText("it was the wrong blue")
        app.buttons["send"].tap()
        XCTAssertTrue(latest.waitForExistence(timeout: 30), "the latest")
        let answer = message("it was the wrong blue")
        XCTAssertTrue(answer.waitForExistence(timeout: 30), "the answer there")
        try await eventually("the answer in sight") { answer.isHittable }
        // (What it answers lies far back: "An earlier message" until it is fetched, seen on Synapse.)
        try await eventually("with what it answers") { answer.label.contains("The cobalt arrived on Monday") }
        XCTAssertFalse(banner.exists, "no banner")
        XCTAssertFalse(element("drafting").exists, "no card")
        XCTAssertTrue(composer.exists, "the box")
        composerHolds("", "the box emptied by sending")
        XCTAssertTrue(corner.waitForNonExistence(timeout: 10), "no button in the corner at the latest")
        shot("older-answered")

        // Words in the box before going far back are not hidden there: the box stays, with
        // them, and the button in the corner leads to the latest, the words still in the box.
        backToTheConversation()
        composer.tap()
        composer.typeText("half a thought about the glaze")
        try await goBack()
        XCTAssertTrue(composer.waitForExistence(timeout: 10), "the box with the words")
        composerHolds("half a thought about the glaze", "the words in it")
        XCTAssertFalse(banner.exists, "no banner over the words")
        XCTAssertTrue(corner.waitForExistence(timeout: 10), "the way to the latest in the corner")
        corner.tap()
        XCTAssertTrue(latest.waitForExistence(timeout: 30), "the latest")
        composerHolds("half a thought about the glaze", "the words still in the box")
        // Emptied in an older part of the room, the box goes: the banner is there again.
        backToTheConversation()
        try await goBack()
        composerHolds("half a thought about the glaze", "the words in the box again")
        // (Touched at the end of its last line, past the words: the cursor there.)
        composer.coordinate(withNormalizedOffset: CGVector(dx: 0.97, dy: 0.85)).tap()
        try await eventually("the box with the keyboard") { composer.value(forKey: "hasKeyboardFocus") as? Bool == true }
        composer.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: "half a thought about the glaze".count))
        XCTAssertTrue(banner.waitForExistence(timeout: 10), "the banner again")
        XCTAssertTrue(composer.waitForNonExistence(timeout: 10), "no box")
    }

    /// Accepts the invitation to `room` in the list of rooms, until `then` is there.
    private func accept(_ room: String, until then: XCUIElement) {
        expandSection("Invites")
        let accept = app.buttons["accept \(room)"]
        XCTAssertTrue(accept.waitForExistence(timeout: 60), "the invitation to \(room)")
        tap(accept, until: then, "the conversation of \(room)")
    }

    /// The way back, once, to where `then` is.
    private func back(to then: XCUIElement) {
        app.navigationBars.buttons.firstMatch.tap()
        XCTAssertTrue(then.waitForExistence(timeout: 30), "the way back")
    }

    /// Types `text` in the search's box, in place of what was there, and puts the keyboard
    /// away with its own key, so that all of what was found can be seen and touched.
    private func seek(_ text: String) {
        let box = element("search")
        XCTAssertTrue(box.waitForExistence(timeout: 30), "the search's box")
        let clear = app.buttons["search-clear"]
        if clear.exists { clear.tap() }
        // iOS's offer to keep the password can come as late as this, when a field is first
        // written in after the sign-in (seen on asaroton, 40 s after it, as the search
        // opened ready to type in): it takes the touch, so it is waited for the first time.
        for attempt in 0..<3 {
            notNowToSavingThePassword(seconds: sought && attempt == 0 ? 0 : 3)
            box.tap()
            if box.value(forKey: "hasKeyboardFocus") as? Bool == true { break }
        }
        sought = true
        box.typeText(text + "\n")
    }

    /// A message the search found whose row holds `text`.
    private func hit(_ text: String) -> XCUIElement {
        app.descendants(matching: .any)
            .matching(NSPredicate(format: "identifier == 'hit' AND label CONTAINS %@", text))
            .firstMatch
    }

    /// Waits for the search to say `status` about itself.
    private func says(_ status: String, _ what: String) {
        let line = app.staticTexts.matching(NSPredicate(format: "identifier == 'search-status' AND label == %@", status)).firstMatch
        XCTAssertTrue(line.waitForExistence(timeout: 30), "\(what): \(status)")
    }

    /// One of the search's two tabs, chosen.
    private func choose(tab: String) {
        let tabs = app.segmentedControls["search-tabs"]
        XCTAssertTrue(tabs.waitForExistence(timeout: 30), "the two tabs")
        tabs.buttons[tab].tap()
    }

    /// Whether each of `days` can be chosen in the calendar the date field `field` opens (in
    /// the month it shows), and the calendar closed again with a touch beside it.
    private func choosable(in field: String, _ days: [(Date, Bool)]) {
        let date = element(field)
        XCTAssertTrue(date.waitForExistence(timeout: 10), "the date field \(field)")
        date.tap()
        let grid = app.datePickers.collectionViews.firstMatch
        XCTAssertTrue(grid.waitForExistence(timeout: 10), "the calendar of \(field)")
        for (day, can) in days {
            let button = calendarDay(day, in: grid)
            XCTAssertEqual(button.isEnabled, can, "\(button.label) to be chosen in \(field)")
        }
        touchBesidePopover()
        XCTAssertTrue(grid.waitForNonExistence(timeout: 10), "the calendar of \(field), closed")
    }

    /// From the choices the chip `chip` opens, `choice`.
    private func choose(_ chip: String, _ choice: String) {
        let offered = app.buttons[choice]
        tap(element(chip), until: offered, "what \(chip) offers", timeout: 10)
        offered.tap()
        XCTAssertTrue(offered.waitForNonExistence(timeout: 10), "the choices gone again")
    }

    /// The chip `identifier`, saying `text`.
    private func chip(_ identifier: String, says text: String) -> XCUIElement {
        app.descendants(matching: .any)
            .matching(NSPredicate(format: "identifier == %@ AND label == %@", identifier, text))
            .firstMatch
    }
}

/// A listener that does nothing with what it hears: for a timeline that is only written to.
private final class Quiet: TimelineListener, @unchecked Sendable {
    func onUpdate(items: [TimelineItem]) {}
}
