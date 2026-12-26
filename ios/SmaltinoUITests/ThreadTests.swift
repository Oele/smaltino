import XCTest

/// Threads: begun under a message, read and answered apart from the conversation, which
/// says under the message how many answers it has and what the latest is; a room's threads
/// in a list in its info; and a find that was said in a thread, which opens that thread.
/// As Android's ChatTest and the web's "a thread is started under a message…".
final class ThreadTests: RoomTest {
    func testReplyWithPhotoPollAndPlaceKeepsTheThreadAndItsExplicitTarget() async throws {
        let lab = try Lab()
        let name = "potter\(Lab.run)"
        let me = try await lab.register(name, "potter-secret-1", signedIn: true)
        let room = "Clay \(Lab.run)"
        let roomId = try await me.createRoom(named: room, invite: [])
        let root = try await me.send("a thread about the workshop", to: roomId)
        let prompt = "show the finished bowl"
        let original = try await me.sayInThread(prompt, under: root, in: roomId)

        app.launchArguments += ["--camera-stand-in"]
        signIn(lab, name, "potter-secret-1")
        tap(app.buttons["room \(room)"], until: element("thread-under"), "the workshop conversation")
        tap(element("thread-under"), until: message(prompt), "the thread about the workshop")

        func choose(_ button: String, answering words: String) {
            press(message(words), until: element("action-reply"), "answer \(words)")
            element("action-reply").tap()
            XCTAssertTrue(element("drafting").waitForExistence(timeout: 10))
            tap(element("attach"), until: element(button), "the attachment panel in a reply")
            element(button).tap()
        }
        func checkReply(to target: String, kind: String) async throws {
            try await eventually("the server received \(kind) as an explicit reply inside the thread") {
                let events = try await me.events(in: roomId)
                guard let sent = events.first(where: { event in
                    content(event)["msgtype"] as? String == kind || (event["type"] as? String)?.hasSuffix(kind) == true
                }) else { return false }
                let rel = relation(sent)
                XCTAssertEqual(rel["rel_type"] as? String, "m.thread")
                XCTAssertEqual(rel["event_id"] as? String, root)
                XCTAssertEqual((rel["m.in_reply_to"] as? [String: Any])?["event_id"] as? String, target)
                XCTAssertNotEqual(rel["is_falling_back"] as? Bool, true)
                return true
            }
            XCTAssertTrue(element("drafting").waitForNonExistence(timeout: 10))
        }

        choose("attach-photo", answering: prompt)
        XCTAssertTrue(element("picked").waitForExistence(timeout: 30))
        app.buttons["send"].tap()
        try await checkReply(to: original, kind: "m.image")

        let pollPrompt = "which glaze should we use?"
        let pollTarget = try await me.sayInThread(pollPrompt, under: root, in: roomId)
        choose("attach-poll", answering: pollPrompt)
        write("Pick a glaze", in: "poll-question")
        write("green", in: "poll-answer-0")
        write("blue\n", in: "poll-answer-1")
        app.buttons["poll-ask"].tap()
        try await checkReply(to: pollTarget, kind: "poll.start")

        let placePrompt = "where is the kiln?"
        let placeTarget = try await me.sayInThread(placePrompt, under: root, in: roomId)
        choose("attach-location", answering: placePrompt)
        XCTAssertTrue(element("map").waitForExistence(timeout: 30))
        let asked = XCUIApplication(bundleIdentifier: "com.apple.springboard").buttons["Allow While Using App"]
        if asked.waitForExistence(timeout: 5) { asked.tap() }
        XCTAssertFalse(app.buttons["share-live"].exists)
        app.buttons["send-place"].tap()
        try await checkReply(to: placeTarget, kind: "m.location")
    }

    func testOlderQuotedAnswerOpensInTheSameThread() async throws {
        let lab = try Lab()
        let run = Lab.run
        let name = "weaver\(run)"
        let me = try await lab.register(name, "weaver-secret-1", signedIn: true)
        let room = "Linen \(run)"
        let roomId = try await me.createRoom(named: room, invite: [])
        let root = try await me.send("a thread about linen", to: roomId)
        let original = "the first skein"
        let target = try await me.sayInThread(original, under: root, in: roomId)
        var events = [root, target]
        for n in 1...200 {
            let id = try await me.sayInThread("thread note \(n)", under: root, in: roomId)
            if n == 1 || n == 200 { events.append(id) }
        }
        app.launchEnvironment["SMALTINO_THREAD_ORDER"] = events.joined(separator: "\n")
        try await me.sayInThread("is this the first one?", under: root, in: roomId, replyingTo: target)

        signIn(lab, name, "weaver-secret-1")
        let roomButton = app.buttons["room \(room)"]
        XCTAssertTrue(roomButton.waitForExistence(timeout: 60))
        let thread = app.buttons["thread-under"]
        tap(roomButton, until: thread, "the thread under the room message")
        let quote = app.buttons["reply-original"]
        tap(thread, until: quote, "the quoted answer at the end of the thread")
        quote.tap()
        let marked = app.descendants(matching: .any).matching(NSPredicate(
            format: "identifier == 'message' AND label CONTAINS %@ AND label CONTAINS %@", "Linked message", original
        )).firstMatch
        XCTAssertTrue(marked.waitForExistence(timeout: 60))
        try await eventually("the marked original in reach after the earlier pages arrive", seconds: 10) { marked.isHittable }
        shot("reply-original-in-thread")
        XCTAssertFalse(marked.label.contains("is this the first one?"))

        // A reachable original can still have the newest page above the root.
        // Keep the first picture, then check the order again after scrolling settles.
        let start = message("a thread about linen")
        let first = app.descendants(matching: .any).matching(NSPredicate(
            format: "identifier == 'message' AND label MATCHES %@", "(?s).*thread note 1([^0-9].*)?"
        )).firstMatch
        let last = message("thread note 200")
        func atStart() -> [CGRect] {
            guard [start, marked, first].allSatisfy({ $0.exists && $0.isHittable }),
                  !(last.exists && last.isHittable) else { return [] }
            let frames = [start.frame, marked.frame, first.frame]
            guard frames.allSatisfy({ !$0.isEmpty }), frames[0].maxY <= frames[1].minY,
                  frames[1].maxY <= frames[2].minY else { return [] }
            return frames
        }
        let until = Date().addingTimeInterval(10)
        var previous = atStart()
        var settled = false
        repeat {
            try await Task.sleep(for: .milliseconds(500))
            let frames = atStart()
            settled = !frames.isEmpty && frames.elementsEqual(previous) { a, b in
                a.insetBy(dx: -0.1, dy: -0.1).contains(b) && b.insetBy(dx: -0.1, dy: -0.1).contains(a)
            }
            previous = frames
        } while !settled && Date() < until
        // Save the second frame even when the pages are still out of order.
        shot("reply-thread-settled")
        if !settled { recordOrder([start, marked, first, last]) }
        XCTAssertTrue(settled, "the root, the marked answer and note 1 should settle in order, without note 200")
        for (row, frame) in zip([start, marked, first], previous) {
            standsStill(row, at: frame, "the start of the thread during capture")
        }
        XCTAssertFalse(last.exists && last.isHittable, "the end of the thread must not precede its start")
        inThread(of: room)

        // The way down used to hide the time on note 16, then on note 19 after the drag.
        // Check the whole message on either side of the button, including in a mirrored layout.
        func numbered(_ number: Int) -> XCUIElement {
            app.descendants(matching: .any).matching(NSPredicate(
                format: "identifier == 'message' AND label MATCHES %@", "(?s).*thread note \(number)([^0-9].*)?"
            )).firstMatch
        }
        let jump = app.buttons["jump-latest"]
        let sixteenth = numbered(16)
        let nineteenth = numbered(19)
        let composer = element("composer")
        let window = app.windows.firstMatch
        let messages = app.scrollViews.containing(.any, identifier: "message").firstMatch
        func beside(_ row: CGRect, _ button: CGRect, _ which: String) {
            XCTAssertTrue(!row.isEmpty && window.frame.contains(row) && row.maxY < composer.frame.minY, which)
            XCTAssertTrue(row.maxX < button.minX || button.maxX < row.minX, "\(which) clear of the way down")
            XCTAssertTrue(window.frame.contains(button) && min(button.width, button.height) >= 44, "the full touch target")
            XCTAssertEqual(jump.label, "Jump to the latest message")
        }
        XCTAssertTrue(jump.exists && jump.isHittable && sixteenth.exists)
        let before = sixteenth.frame
        let settledButton = jump.frame
        note("thread before swipe note16=\(before) jump=\(settledButton)")
        beside(before, settledButton, "note 16 before the swipe")
        window.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.55))
            .press(forDuration: 0.1, thenDragTo: window.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.43)),
                   withVelocity: .slow, thenHoldForDuration: 0.2)
        if sixteenth.exists { still(sixteenth) }
        let row = sixteenth.exists ? sixteenth.frame : .zero
        let button = jump.exists ? jump.frame : .zero
        let view = messages.exists ? messages.frame.intersection(window.frame) : .zero
        note("thread after swipe note16=\(row) jump=\(button) view=\(view)")
        shot("reply-thread-time")
        let next = nineteenth.exists ? nineteenth.frame : .zero
        note("thread after swipe note19=\(next) jump=\(button)")
        XCTAssertTrue(nineteenth.exists && nineteenth.isHittable && view.contains(next), "the whole of note 19 in sight")
        beside(next, button, "note 19 after the swipe")
        XCTAssertTrue(!row.isEmpty && view.contains(row) && sixteenth.isHittable, "the whole of note 16 in sight")
        XCTAssertTrue(!button.isEmpty && jump.isHittable && jump.isEnabled, "the way down still in reach")
        XCTAssertLessThan(row.minY, before.minY, "the finger moved the note up")
        XCTAssertLessThanOrEqual(row.maxY, button.minY, "the time on note 16 clear of the way down")
        standsStill(sixteenth, at: row, "note 16 during capture")
        standsStill(jump, at: button, "the way down during capture")
        XCTAssertTrue(element("day-chip").waitForNonExistence(timeout: 5), "the floating day goes away")
        shot("reply-thread-clear")
        standsStill(nineteenth, at: next, "note 19 after the day disappears")
        standsStill(jump, at: button, "the way down after the day disappears")
        inThread(of: room)

        jump.tap()
        let reply = message("is this the first one?")
        try await eventually("back at the quoted answer at the end of the thread", seconds: 10) {
            guard !jump.exists, reply.exists, quote.exists, quote.isHittable,
                  messages.exists, composer.exists else { return false }
            let frame = reply.frame
            return frame.intersects(quote.frame) && messages.frame.intersection(window.frame).contains(frame)
                && frame.maxY < composer.frame.minY
        }
        inThread(of: room)
        shot("reply-thread-latest")
        back()
        XCTAssertTrue(app.buttons["room-title"].waitForExistence(timeout: 30), "a single back returns to the room")
        shot("reply-thread-room")
    }

    func testAThreadIsBegunReadAndAnsweredApartFromTheConversation() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "tess\(run)"
        try await lab.register(me, "tess-secret-1")
        let ulf = try await lab.register("ulf\(run)", "ulf-secret-1", signedIn: true)
        let myId = "@\(me):\(ulf.server)"
        let room = "Lunch \(run)"
        let roomId = try await ulf.createRoom(named: room, invite: [myId])
        let question = try await ulf.send("lunch at one?", to: roomId)

        signIn(lab, me, "tess-secret-1")
        accept(room, saying: "lunch at one?")
        XCTAssertFalse(app.buttons["thread-under"].exists, "no thread under it yet")

        // Begun from what can be done with the message: the thread comes in over the
        // conversation, with the message it hangs under and a box of its own.
        press(message("lunch at one?"), until: element("action-thread"), "the way into a thread")
        shot("thread-action")
        element("action-thread").tap()
        inThread(of: room)
        XCTAssertTrue(message("lunch at one?").waitForExistence(timeout: 30), "the message it hangs under")
        write("soup, in the thread", in: "composer")
        app.buttons["send"].tap()
        XCTAssertTrue(message("soup, in the thread").waitForExistence(timeout: 30), "the answer in the thread")
        var soup = ""
        try await eventually("the answer at Ulf, in the thread under his question") {
            guard let found = try await ulf.events(in: roomId).first(where: { body($0) == "soup, in the thread" }) else { return false }
            XCTAssertEqual(relation(found)["rel_type"] as? String, "m.thread")
            XCTAssertEqual(relation(found)["event_id"] as? String, question)
            soup = found["event_id"] as! String
            return true
        }

        // What Ulf answers there comes in as it is said.
        let bread = try await ulf.sayInThread("bread too", under: question, in: roomId)
        XCTAssertTrue(message("bread too").waitForExistence(timeout: 30), "Ulf's answer, in the thread")
        shot("thread")

        // As in the room: an answer to one of its messages, which stays in the thread; no
        // thread under a thread.
        press(message("bread too"), until: element("action-reply"), "what can be done with a message of the thread")
        XCTAssertFalse(element("action-thread").exists, "no thread of its own for what is said in one")
        element("action-reply").tap()
        let drafting = element("drafting")
        XCTAssertTrue(drafting.waitForExistence(timeout: 10), "the card of what is answered")
        XCTAssertTrue(drafting.label.contains("bread too"), drafting.label)
        let composer = element("composer")
        typeAtTheEnd(of: composer, "rye, if there is any")
        app.buttons["send"].tap()
        let rye = message("rye, if there is any")
        XCTAssertTrue(rye.waitForExistence(timeout: 30), "the answer to Ulf's")
        XCTAssertTrue(rye.label.contains("bread too"), "which quotes his: \(rye.label)")
        let quote = app.buttons.matching(NSPredicate(format: "identifier == 'reply-original' AND value CONTAINS %@", "bread too")).firstMatch
        quote.tap()
        let linked = app.descendants(matching: .any).matching(NSPredicate(
            format: "identifier == 'message' AND label CONTAINS 'Linked message' AND label CONTAINS 'bread too'"
        )).firstMatch
        XCTAssertTrue(linked.waitForExistence(timeout: 30), "the quoted message marked in the thread")
        XCTAssertFalse(linked.label.contains("rye, if there is any"))
        try await eventually("the answer at Ulf: to his message, in the thread") {
            guard let found = try await ulf.events(in: roomId).first(where: { body($0)?.contains("rye, if there is any") == true }) else { return false }
            XCTAssertEqual(relation(found)["rel_type"] as? String, "m.thread")
            XCTAssertEqual(relation(found)["event_id"] as? String, question)
            XCTAssertEqual((relation(found)["m.in_reply_to"] as? [String: Any])?["event_id"] as? String, bread)
            XCTAssertNotEqual(relation(found)["is_falling_back"] as? Bool, true, "an answer of its own, not the stand-in for one")
            return true
        }

        // A reaction, with one touch.
        press(message("bread too"), until: element("react 👍"), "the reactions offered")
        element("react 👍").tap()
        XCTAssertTrue(reactionSaying("👍 1").waitForExistence(timeout: 30), "the reaction under Ulf's answer")
        try await eventually("the reaction at Ulf") {
            try await ulf.events(in: roomId).contains { event in
                relation(event)["rel_type"] as? String == "m.annotation" && relation(event)["event_id"] as? String == bread
                    && relation(event)["key"] as? String == "👍" && event["sender"] as? String == myId
            }
        }

        // And a correction of what Tess wrote there.
        press(message("soup, in the thread"), until: element("action-edit"), "a correction offered")
        element("action-edit").tap()
        XCTAssertTrue(drafting.waitForExistence(timeout: 10), "the card of a correction")
        XCTAssertEqual(composer.value as? String, "soup, in the thread")
        typeAtTheEnd(of: composer, ", and salad")
        app.buttons["send"].tap()
        let corrected = message("soup, in the thread, and salad")
        XCTAssertTrue(corrected.waitForExistence(timeout: 30), "the new words")
        XCTAssertTrue(corrected.label.contains("(edited)"), corrected.label)
        try await eventually("the correction at Ulf") {
            try await ulf.events(in: roomId).contains { event in
                relation(event)["rel_type"] as? String == "m.replace" && relation(event)["event_id"] as? String == soup
                    && (content(event)["m.new_content"] as? [String: Any])?["body"] as? String == "soup, in the thread, and salad"
            }
        }
        shot("thread-answered")

        // What is written in the thread's box and not sent stays the thread's.
        typeAtTheEnd(of: composer, "not sent yet")

        // Back in the conversation: the message says how many answers it has, and the
        // latest; the answers themselves are not there. Nor what waits in the thread's box.
        back()
        let under = app.buttons["thread-under"]
        XCTAssertTrue(under.waitForExistence(timeout: 30), "the thread under the message")
        XCTAssertTrue(app.buttons["room-title"].waitForExistence(timeout: 30), "the conversation's own bar")
        try await eventually("how many answers it has, and the latest") {
            under.label.contains("3 replies") && under.label.contains("rye, if there is any")
        }
        XCTAssertFalse(message("soup, in the thread").exists, "the answers are read in the thread, not here")
        XCTAssertFalse(message("bread too").exists, "nor Ulf's")
        XCTAssertEqual(composer.value as? String ?? "", "", "the conversation's own box is empty")
        shot("thread-under")

        // It moves with the thread: another answer of Ulf's. And what is said in the
        // conversation is not said in the thread.
        try await ulf.sayInThread("and cheese", under: question, in: roomId)
        try await eventually("one more answer, the latest now") {
            under.label.contains("4 replies") && under.label.contains("and cheese")
        }
        try await ulf.send("the kiln is on, by the way", to: roomId)
        XCTAssertTrue(message("the kiln is on, by the way").waitForExistence(timeout: 30), "said in the conversation")

        // A touch on it opens the thread: all of it, and what was being written there.
        tap(under, until: element("thread-title"), "the thread, from under its message")
        inThread(of: room)
        for said in ["lunch at one?", "soup, in the thread, and salad", "bread too", "rye, if there is any", "and cheese"] {
            XCTAssertTrue(message(said).waitForExistence(timeout: 30), "in the thread: \(said)")
        }
        XCTAssertFalse(message("the kiln is on, by the way").exists, "what was said in the conversation is not in the thread")
        XCTAssertEqual(composer.value as? String, "not sent yet", "what was being written in the thread")

        // Under a message of one's own as well: begun the same way, and said under it.
        back()
        XCTAssertTrue(app.buttons["room-title"].waitForExistence(timeout: 30), "the conversation again")
        XCTAssertTrue(element("thread-title").waitForNonExistence(timeout: 10), "the thread gone from over it")
        write("who washes the bowls?", in: "composer")
        app.buttons["send"].tap()
        XCTAssertTrue(message("who washes the bowls?").waitForExistence(timeout: 30), "Tess's own question")
        var bowls = ""
        try await eventually("Tess's question at Ulf") {
            guard let found = try await ulf.events(in: roomId).first(where: { body($0) == "who washes the bowls?" }) else { return false }
            XCTAssertNil(relation(found)["rel_type"], "said in the conversation, not in a thread")
            bowls = found["event_id"] as! String
            return true
        }
        press(message("who washes the bowls?"), until: element("action-thread"), "the way into a thread, under a message of one's own")
        element("action-thread").tap()
        inThread(of: room)
        XCTAssertTrue(message("who washes the bowls?").waitForExistence(timeout: 30), "the message it hangs under")
        XCTAssertFalse(message("lunch at one?").exists, "another thread than the first")
        XCTAssertEqual(composer.value as? String ?? "", "", "with a box of its own, empty")
        write("I do, after lunch", in: "composer")
        app.buttons["send"].tap()
        XCTAssertTrue(message("I do, after lunch").waitForExistence(timeout: 30), "the answer in the second thread")
        try await eventually("the answer at Ulf, in the thread under Tess's question") {
            try await ulf.events(in: roomId).contains { event in
                body(event) == "I do, after lunch" && relation(event)["rel_type"] as? String == "m.thread"
                    && relation(event)["event_id"] as? String == bowls
            }
        }
        back()
        let own = app.buttons.matching(NSPredicate(format: "identifier == 'thread-under' AND label CONTAINS 'I do, after lunch'")).firstMatch
        XCTAssertTrue(own.waitForExistence(timeout: 30), "the thread under Tess's own message")
        XCTAssertTrue(own.label.contains("1 reply"), own.label)
        XCTAssertEqual(app.buttons.matching(identifier: "thread-under").count, 2, "two threads in the conversation, each under its message")
        shot("thread-under-own")
    }

    /// The room's threads in a list, in its info: none at first; then each by the message
    /// it hangs under, with how many answers and the latest, those with the latest answers
    /// first; a touch opens one, and the list is up to date on the way back.
    func testARoomsThreadsAreListedInItsInfo() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "vera\(run)"
        try await lab.register(me, "vera-secret-1")
        let wim = try await lab.register("wim\(run)", "wim-secret-1", signedIn: true)
        let myId = "@\(me):\(wim.server)"
        let room = "Firing plan \(run)"
        let roomId = try await wim.createRoom(named: room, invite: [myId])
        let friday = try await wim.send("who fires on Friday?", to: roomId)
        let clay = try await wim.send("who brings the clay?", to: roomId)

        signIn(lab, me, "vera-secret-1")
        accept(room, saying: "who brings the clay?")

        // No threads yet: said so.
        let row = element("threads-row")
        touch(app.buttons["room-title"], until: row, "the room's info, with the way to its threads")
        touch(row, until: element("threads-none"), "the page of threads, with none")
        XCTAssertEqual(element("threads-none").label, "No threads in this room yet.")
        back()
        XCTAssertTrue(row.waitForExistence(timeout: 30), "the room's info again")

        // Two threads: Friday's with two answers, then the clay's with one, which is the latest.
        try await wim.sayInThread("I can, from nine", under: friday, in: roomId)
        try await wim.sayInThread("then I glaze", under: friday, in: roomId)
        try await wim.sayInThread("I do, two bags", under: clay, in: roomId)
        let threads = app.descendants(matching: .any).matching(identifier: "room-thread")
        touch(row, until: threads.firstMatch, "the page of threads")
        try await eventually("both threads, the one with the latest answer first") {
            threads.count == 2 && threads.element(boundBy: 0).label.contains("who brings the clay?")
                && threads.element(boundBy: 1).label.contains("who fires on Friday?")
        }
        let (first, second) = (threads.element(boundBy: 0).label, threads.element(boundBy: 1).label)
        XCTAssertTrue(first.contains("wim\(run)") && first.contains("1 reply") && first.contains("I do, two bags"), first)
        XCTAssertTrue(second.contains("wim\(run)") && second.contains("2 replies") && second.contains("then I glaze"), second)
        shot("threads")

        // A touch opens one, over the list: the message it hangs under and its answers.
        threads.element(boundBy: 1).tap()
        inThread(of: room)
        for said in ["who fires on Friday?", "I can, from nine", "then I glaze"] {
            XCTAssertTrue(message(said).waitForExistence(timeout: 30), "in the thread: \(said)")
        }
        XCTAssertFalse(message("I do, two bags").exists, "the other thread's answer is not in this one")
        write("and I unload on Monday", in: "composer")
        app.buttons["send"].tap()
        XCTAssertTrue(message("and I unload on Monday").waitForExistence(timeout: 30), "Vera's answer")
        try await eventually("Vera's answer at Wim, in Friday's thread") {
            try await wim.events(in: roomId).contains { event in
                body(event) == "and I unload on Monday" && relation(event)["rel_type"] as? String == "m.thread"
                    && relation(event)["event_id"] as? String == friday
            }
        }

        // Back leads to the list, which has that answer: Friday's thread is the first now.
        back()
        try await eventually("the list again, with Vera's answer in it", seconds: 60) {
            threads.count == 2 && threads.element(boundBy: 0).label.contains("who fires on Friday?")
                && threads.element(boundBy: 0).label.contains("3 replies")
                && threads.element(boundBy: 0).label.contains("and I unload on Monday")
        }
        shot("threads-after")

        // And from the list by way of the info to the conversation, which says the same.
        back()
        XCTAssertTrue(row.waitForExistence(timeout: 30), "the room's info")
        back()
        let under = app.buttons.matching(NSPredicate(format: "identifier == 'thread-under' AND label CONTAINS '3 replies'")).firstMatch
        XCTAssertTrue(under.waitForExistence(timeout: 30), "three answers under Friday's question, in the conversation")
        XCTAssertTrue(under.label.contains("and I unload on Monday"), under.label)
    }

    /// A message that a search found and that was said in a thread is read there: its
    /// thread is opened with it, over the conversation, which goes to the message the thread
    /// hangs under, far back as that is. The ways back lead to the conversation and then to
    /// the search.
    func testAFindSaidInAThreadOpensThatThread() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "xan\(run)"
        try await lab.register(me, "xan-secret-1")
        let yke = try await lab.register("yke\(run)", "yke-secret-1", signedIn: true)
        let myId = "@\(me):\(yke.server)"
        let room = "Glaze notes \(run)"
        let roomId = try await yke.createRoom(named: room, invite: [])
        let question = try await yke.send("which glaze for the tall vases?", to: roomId)
        try await yke.sayInThread("the celadon, thinly", under: question, in: roomId)
        try await yke.sayInThread("or the tenmoku over iron", under: question, in: roomId)
        // Far more is said after it than is at hand when the room is opened, or comes to
        // hand while a message is looked for in it.
        for n in 1...300 { try await yke.send("vase \(n) is trimmed", to: roomId) }
        try await yke.invite(myId, to: roomId)

        signIn(lab, me, "xan-secret-1")
        accept(room, saying: "vase 300 is trimmed")

        // The server finds the answer, which was said in the thread.
        tap(app.buttons["room-search"], until: element("search"), "the search of this conversation")
        let box = element("search")
        for _ in 0..<3 {
            notNowToSavingThePassword(seconds: 3)
            box.tap()
            if box.value(forKey: "hasKeyboardFocus") as? Bool == true { break }
        }
        box.typeText("tenmoku\n")
        let hit = app.descendants(matching: .any)
            .matching(NSPredicate(format: "identifier == 'hit' AND label CONTAINS 'or the tenmoku over iron'")).firstMatch
        XCTAssertTrue(hit.waitForExistence(timeout: 30), "the answer, found")

        // A touch opens its thread, with the answer in it.
        hit.tap()
        inThread(of: room, seconds: 60)
        let found = message("or the tenmoku over iron")
        XCTAssertTrue(found.waitForExistence(timeout: 30), "the found answer, in its thread")
        try await eventually("the found answer in sight") { found.isHittable }
        shot("found-in-thread")
        XCTAssertTrue(message("which glaze for the tall vases?").exists, "under the message the thread hangs under")
        XCTAssertTrue(message("the celadon, thinly").exists, "with the other answer")
        XCTAssertTrue(element("looking").waitForNonExistence(timeout: 30), "no longer said to be looked for")
        XCTAssertTrue(element("composer").exists, "a thread is answered in, wherever its message lies")

        // Back from the thread: the conversation, at the message the thread hangs under, far
        // back as it is, with the way to the latest.
        back()
        let toLatest = app.buttons["to-latest"]
        XCTAssertTrue(toLatest.waitForExistence(timeout: 60), "the older part of the conversation")
        let asked = message("which glaze for the tall vases?")
        XCTAssertTrue(asked.waitForExistence(timeout: 30), "the message the thread hangs under")
        try await eventually("that message in sight") { asked.isHittable }
        XCTAssertTrue(element("looking").waitForNonExistence(timeout: 30), "found")
        XCTAssertFalse(message("or the tenmoku over iron").exists, "its answers are not in the conversation")
        shot("found-thread-root")
        // From that older part too, the line under the message leads into the thread.
        let under = app.buttons["thread-under"]
        XCTAssertTrue(under.waitForExistence(timeout: 30), "the thread under the message, in an older part of the conversation")
        XCTAssertTrue(under.label.contains("2 replies"), under.label)
        tap(under, until: element("thread-title"), "the thread, from an older part of the conversation")
        XCTAssertTrue(message("the celadon, thinly").waitForExistence(timeout: 30), "the thread's answers")
        back()
        XCTAssertTrue(toLatest.waitForExistence(timeout: 60), "the older part of the conversation again")

        // And back from there: the search, as it was.
        back()
        XCTAssertTrue(hit.waitForExistence(timeout: 30), "the search, with its find")
        XCTAssertEqual(element("search").value as? String, "tenmoku", "what was typed is still there")
    }

    /// In an encrypted room, with someone on the app's own core: the thread under a message
    /// as the conversation shows it, read and answered there, the answer read by the other;
    /// and listed in the room's info, by its message and the number of answers (the latest,
    /// which the server hands on encrypted, is said there only where the device can read it).
    func testAThreadInAnEncryptedRoom() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "zef\(run)"
        try await lab.register(me, "zef-secret-1")
        try await lab.register("abe\(run)", "abe-secret-1")
        let abe = try await Peer.signIn(lab, "abe\(run)", "abe-secret-1")
        let server = abe.client.userId().split(separator: ":", maxSplits: 1)[1]
        let room = "Cones \(run)"

        signIn(lab, me, "zef-secret-1")
        XCTAssertTrue(showing("No conversations yet.").waitForExistence(timeout: 60), "an empty room list")
        let roomId = try await abe.client.createRoom(name: room, invite: ["@\(me):\(server)"], encrypted: true, space: nil)
        expandSection("Invites")
        let accept = app.buttons["accept \(room)"]
        XCTAssertTrue(accept.waitForExistence(timeout: 60), "the invitation to \(room)")
        tap(accept, until: element("composer"), "the conversation of \(room)")

        // Abe asks, and answers himself in a thread under it.
        let abes = ThreadHeard()
        let said = try await abe.client.openTimeline(roomId: roomId, listener: abes)
        try await said.sendText(text: "glaze test on Tuesday?")
        XCTAssertTrue(message("glaze test on Tuesday?").waitForExistence(timeout: 60), "Abe's question")
        var question = ""
        try await eventually("the question with the server") {
            guard let sent = abes.eventId(of: "glaze test on Tuesday?") else { return false }
            question = sent
            return true
        }
        let answers = ThreadHeard()
        let thread = try await abe.client.openThread(roomId: roomId, rootEventId: question, listener: answers)
        try await thread.sendText(text: "I bring the cones")

        // Under the question: one answer, and what it says, which this device can read.
        let under = app.buttons["thread-under"]
        XCTAssertTrue(under.waitForExistence(timeout: 60), "the thread under Abe's question")
        try await eventually("one answer, and what it says") {
            under.label.contains("1 reply") && under.label.contains("I bring the cones")
        }
        XCTAssertFalse(message("I bring the cones").exists, "the answer is read in the thread, not here")
        shot("thread-under-encrypted")

        // Read and answered in the thread; Abe reads the answer there.
        tap(under, until: element("thread-title"), "the thread")
        inThread(of: room)
        XCTAssertTrue(message("glaze test on Tuesday?").waitForExistence(timeout: 30), "the question")
        XCTAssertTrue(message("I bring the cones").waitForExistence(timeout: 30), "Abe's answer")
        write("and I the tongs", in: "composer")
        app.buttons["send"].tap()
        XCTAssertTrue(message("and I the tongs").waitForExistence(timeout: 30), "Zef's answer")
        try await eventually("Zef's answer at Abe, in the thread", seconds: 60) {
            answers.eventId(of: "and I the tongs") != nil
        }
        XCTAssertNil(abes.eventId(of: "and I the tongs"), "and not in Abe's conversation")
        shot("thread-encrypted")
        back()
        try await eventually("two answers under the question") { under.exists && under.label.contains("2 replies") }

        // Listed in the room's info, by its message, with how many answers it has.
        let row = element("threads-row")
        touch(app.buttons["room-title"], until: row, "the room's info, with the way to its threads")
        let listed = app.descendants(matching: .any).matching(identifier: "room-thread").firstMatch
        touch(row, until: listed, "the thread, listed")
        try await eventually("by its message, with its two answers") {
            listed.label.contains("glaze test on Tuesday?") && listed.label.contains("2 replies")
        }
        shot("threads-encrypted")
        _ = (said, thread)
    }

    /// On failure only, after both pictures. A fresh list might put the rows right,
    /// so take the readings first and never decide the assertion on the new list.
    private func recordOrder(_ rows: [XCUIElement]) {
        let bounds = rows.map { row -> String in
            guard row.exists else { return "missing" }
            let frame = row.frame
            return "\(row.isHittable),\(frame.minY),\(frame.maxY)"
        }
        note("thread rows root original first last " + bounds.joined(separator: " "))
        let title = element("thread-title")
        guard title.exists, title.isHittable, title.value as? String == "idle" else {
            note("thread order unavailable")
            return
        }
        title.tap()
        let reset = XCTNSPredicateExpectation(predicate: NSPredicate(format: "value BEGINSWITH 'whole '"), object: title)
        _ = XCTWaiter().wait(for: [reset], timeout: 5)
        guard title.exists, let reading = title.value as? String,
              reading.hasPrefix("whole ") || reading.hasPrefix("before ") else {
            note("thread order unavailable")
            return
        }
        note("thread order \(reading)")
    }

    /// Waits for a thread of `room` to be what is on screen: its bar says so, and the
    /// conversation's own is gone.
    private func inThread(of room: String, seconds: TimeInterval = 30) {
        let title = element("thread-title")
        XCTAssertTrue(title.waitForExistence(timeout: seconds), "the thread")
        XCTAssertTrue(title.label.contains("Thread") && title.label.contains(room), "a thread of \(room): \(title.label)")
        XCTAssertTrue(app.buttons["room-title"].waitForNonExistence(timeout: 10), "the thread alone: no way to the room's info from it")
        XCTAssertFalse(app.buttons["room-search"].exists, "nor a search of its own")
    }

    /// Types `text` into `field` after what it holds: a touch at its far end puts the cursor
    /// there (and opens the keyboard, if it is not open yet).
    private func typeAtTheEnd(of field: XCUIElement, _ text: String) {
        field.coordinate(withNormalizedOffset: CGVector(dx: 0.97, dy: 0.5)).tap()
        field.typeText(text)
    }

    /// A reaction under a message, by what it reads, such as "👍 1".
    private func reactionSaying(_ label: String) -> XCUIElement {
        app.buttons.matching(NSPredicate(format: "identifier == 'reaction' AND label == %@", label)).firstMatch
    }
}

private func content(_ event: [String: Any]) -> [String: Any] { event["content"] as? [String: Any] ?? [:] }
private func relation(_ event: [String: Any]) -> [String: Any] { content(event)["m.relates_to"] as? [String: Any] ?? [:] }
private func body(_ event: [String: Any]) -> String? { content(event)["body"] as? String }

private extension Someone {
    /// Says something in the thread under the message `root`, as a client that knows
    /// threads does: and gives the answer's event ID.
    @discardableResult
    func sayInThread(_ text: String, under root: String, in roomId: String, replyingTo: String? = nil) async throws -> String {
        let room = roomId.addingPercentEncoding(withAllowedCharacters: .alphanumerics)!
        let answer = try await lab.call("PUT", "/_matrix/client/v3/rooms/\(room)/send/m.room.message/\(UUID().uuidString)", [
            "msgtype": "m.text", "body": text,
            "m.relates_to": ["rel_type": "m.thread", "event_id": root, "is_falling_back": replyingTo == nil, "m.in_reply_to": ["event_id": replyingTo ?? root]],
        ], token: token)
        return answer["event_id"] as! String
    }
}

/// What a timeline of the other side holds, kept as it comes (on the core's threads, hence
/// the lock): to find a message there by its words.
private final class ThreadHeard: TimelineListener, @unchecked Sendable {
    private let lock = NSLock()
    private var items: [TimelineItem] = []

    func onUpdate(items: [TimelineItem]) { lock.withLock { self.items = items } }

    /// The event ID of the message that says `text`, once it is with the server.
    func eventId(of text: String) -> String? {
        lock.withLock {
            for item in items {
                guard case let .event(_, eventId, _, _, _, _, _, _, body, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _) = item,
                      case let .text(said, _) = body, said == text else { continue }
                return eventId
            }
            return nil
        }
    }
}
