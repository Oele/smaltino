import XCTest

// What the tests of a conversation's furniture, of polls and of places share, and ask of
// the lab server straight through the Matrix API.

extension Someone {
    /// Sends an event of any kind into a room, and gives its event ID.
    @discardableResult
    func sendEvent(_ type: String, _ content: [String: Any], to roomId: String) async throws -> String {
        let answer = try await lab.call(
            "PUT", "/_matrix/client/v3/rooms/\(quoted(roomId))/send/\(quoted(type))/\(UUID().uuidString)", content, token: token)
        return answer["event_id"] as! String
    }

    /// Makes an encrypted room and invites `invite` to it. (This account, acting through
    /// the API, has no keys and reads nothing there: the app does.)
    func createSealedRoom(named name: String, invite: [String] = []) async throws -> String {
        let answer = try await lab.call("POST", "/_matrix/client/v3/createRoom", [
            "name": name, "preset": "private_chat", "invite": invite,
            "initial_state": [["type": "m.room.encryption", "state_key": "", "content": ["algorithm": "m.megolm.v1.aes-sha2"]]],
        ], token: token)
        return answer["room_id"] as! String
    }

    /// Up to where this account has read the room when it last left it, as the server
    /// keeps it for the account; nil where it keeps nothing.
    func leftAt(in roomId: String) async -> String? {
        let kept = try? await lab.call(
            "GET", "/_matrix/client/v3/user/\(quoted(userId))/rooms/\(quoted(roomId))/account_data/m.fully_read", token: token)
        return kept?["event_id"] as? String
    }
}

extension Lab {
    /// The same lab server, reached through the lab proxy (scripts/lab-proxy.py), which
    /// answers in its place where a test says so.
    init(through proxy: String) {
        url = proxy
    }
}

/// What the tests of a conversation's furniture, of polls and of places share.
class FurnitureTest: RoomTest {
    /// Whether `element` is on the screen where a finger could reach it: not scrolled out of
    /// sight, nor under the box or a bar.
    func inSight(_ element: XCUIElement) -> Bool {
        element.exists && element.isHittable
    }

    /// Draws the conversation down under a finger, towards what was said before: `screens`
    /// of it, slowly, so that it is where the finger left it.
    func goBack(by screens: Double = 0.25, times: Int = 3) {
        let window = app.windows.firstMatch
        for _ in 0..<times {
            window.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.35))
                .press(forDuration: 0.1, thenDragTo: window.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.35 + screens)),
                       withVelocity: .slow, thenHoldForDuration: 0.2)
        }
    }

    /// Writes `text` in the box of the open conversation and sends it.
    func say(_ text: String) {
        let composer = element("composer")
        XCTAssertTrue(composer.waitForExistence(timeout: 30), "the box to write in")
        notNowToSavingThePassword(seconds: 0)
        composer.tap()
        composer.typeText(text)
        app.buttons["send"].tap()
        XCTAssertTrue(message(text).waitForExistence(timeout: 30), "what was sent: \(text)")
    }

    /// Writes `text` in the box and sends it just as the room stops letting the user write:
    /// it waits at the lab proxy (`HeldSends`, the app signed in through it as `name`) while
    /// `mute` changes the room and the app shows the line in the box's place; then it goes on,
    /// and the server refuses it.
    func sayAsMuted(_ text: String, through proxy: String, as name: String, mute: () async throws -> Void) async throws {
        let held = try await HeldSends.start(proxy, signedInAs: name)
        say(text)
        try await eventually("\(text): held on its way") { try await held.holding() }
        try await mute()
        XCTAssertTrue(element("may-not-post").waitForExistence(timeout: 30), "the line in the box's place")
        try await held.release()
    }
}

/// The lab proxy that scripts/ios.sh starts for a run, if there is one.
func labProxy() -> String? {
    ProcessInfo.processInfo.environment["SMALTINO_PROXY"].flatMap { $0.isEmpty ? nil : $0 }
}

/// Asks the lab proxy something about itself, and gives its answer.
func askProxy(_ proxy: String, _ method: String, _ path: String, _ body: [String: Any]? = nil) async throws -> Any {
    var request = URLRequest(url: URL(string: proxy + path)!)
    request.httpMethod = method
    if let body {
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        request.httpBody = try JSONSerialization.data(withJSONObject: body)
    }
    let (data, _) = try await URLSession.shared.data(for: request)
    return (try? JSONSerialization.jsonObject(with: data)) ?? [String: Any]()
}

/// The messages the app sends, held at the lab proxy on their way to the server until
/// `release` (a "stall": the server has not seen them yet): for one sent just before the
/// room stopped letting the user write, which the server then refuses. (Where the user may not write the app offers no box, only a line in
/// its place, so that is how such a refusal comes.) About the app's requests alone, by its
/// access token, learnt from what it asked the proxy as `name`.
struct HeldSends {
    let proxy: String
    let id: Int

    /// With `path`, other requests than the messages: those whose path fits that expression.
    static func start(_ proxy: String, signedInAs name: String, _ method: String = "PUT",
                      path: String = "/send/m\\.room\\.(message|encrypted)/") async throws -> HeldSends {
        var token: String?
        for select in [["path": name], ["body": name]] where token == nil {
            let entries = try await askProxy(proxy, "POST", "/_proxy/log", select) as? [[String: Any]] ?? []
            token = entries.compactMap { $0["token"] as? String }.first { !$0.isEmpty }
        }
        guard let token else { throw LabError(what: "the app's access token, at the lab proxy") }
        let made = try await askProxy(proxy, "POST", "/_proxy/rules", [
            "action": "stall", "method": method, "path": path, "token": token,
        ]) as? [String: Any]
        guard let id = made?["id"] as? Int else { throw LabError(what: "a rule at the lab proxy") }
        return HeldSends(proxy: proxy, id: id)
    }

    /// Whether a message is held now.
    func holding() async throws -> Bool {
        let rules = try await askProxy(proxy, "GET", "/_proxy/rules") as? [[String: Any]] ?? []
        return rules.contains { $0["id"] as? Int == id && ($0["holding"] as? Int ?? 0) > 0 }
    }

    /// Lets what is held go on, and holds nothing more.
    func release() async throws {
        _ = try await askProxy(proxy, "DELETE", "/_proxy/rules/\(id)")
    }
}

/// The lab proxy's log of the requests that `query` selects (`POST /_proxy/log`), once each
/// of them is over: answered ("done") or given up by its client ("gone"). The proxy notes what
/// a client got only after it has sent it, so a log read the moment the app has its answer
/// can still show that request under way, its status null. Waits five seconds at most, then
/// gives the log as it is, for the caller's assertion to show. (As the core tests'
/// `Proxy::log_settled`. Not for a request that is meant to be still held.)
func proxyLogSettled(_ proxy: String, _ query: [String: Any]) async throws -> [[String: Any]] {
    let until = Date().addingTimeInterval(5)
    while true {
        let log = try await askProxy(proxy, "POST", "/_proxy/log", query) as? [[String: Any]] ?? []
        let over = log.allSatisfy { ["done", "gone"].contains($0["state"] as? String) }
        if over || Date() > until { return log }
        try await Task.sleep(for: .milliseconds(10))
    }
}

extension AppTest {
    /// Has the lab proxy tell the app signed in as `name` what its server says of link previews
    /// (`m.preview_url` among its capabilities, Matrix 1.20): that it makes them or not
    /// (`enabled`), or (nil) nothing at all, as a server from before 1.20 says. For that session
    /// alone: classes run side by side through one proxy, and the first rule that fits is
    /// applied. The lab Synapse says it makes none, the lab asaroton that it does: a test that
    /// has previews answered for its pages says nothing, and the app asks for them as it always
    /// did. The core reads it once a session, the first time a conversation wants it: said
    /// after the sign-in, before a conversation opens. Taken out again when the test is over.
    func previewsSaid(_ proxy: String, for name: String, _ enabled: Bool?) async throws {
        // The device keys that the app uploads at sign-in carry its user ID, so their request
        // names its token (as UserAgentTests finds it).
        var token: String?
        let until = Date().addingTimeInterval(60)
        while token == nil, Date() < until {
            let uploads = try await askProxy(proxy, "POST", "/_proxy/log", ["path": "/keys/upload$", "body": name]) as? [[String: Any]]
            token = uploads?.compactMap { $0["token"] as? String }.first { !$0.isEmpty }
            if token == nil { try await Task.sleep(for: .milliseconds(300)) }
        }
        var rule: [String: Any] = [
            "path": "/capabilities", "token": try XCTUnwrap(token, "the app's session, by the keys it uploaded"),
            "member": ["capabilities", "m.preview_url"],
        ]
        if let enabled {
            rule["action"] = "set"
            rule["json"] = ["enabled": enabled]
        } else {
            rule["action"] = "strip"
        }
        let created = try await askProxy(proxy, "POST", "/_proxy/rules", rule) as? [String: Any]
        let id = try XCTUnwrap(created?["id"] as? Int, "the proxy rule's number")
        addTeardownBlock { Self.removeProxyRule(proxy, id) }
    }

    /// Takes a rule of the lab proxy out again, and lets go of what it still holds. (Waited for
    /// without the main actor: also in a teardown block, which XCTest runs on the main thread
    /// after a failed assertion, where waiting for the main actor waits for ever.)
    nonisolated static func removeProxyRule(_ proxy: String, _ id: Int) {
        var request = URLRequest(url: URL(string: proxy + "/_proxy/rules/\(id)")!)
        request.httpMethod = "DELETE"
        let done = DispatchSemaphore(value: 0)
        URLSession.shared.dataTask(with: request) { _, _, _ in done.signal() }.resume()
        _ = done.wait(timeout: .now() + 10)
    }
}

/// A conversation's own furniture: links shown with what their page says, effects, the day
/// of what is at the top, the way to a date and to what is new, and the distances in a
/// message. As the web's and Android's tests of the same.
final class ConversationTests: FurnitureTest {
    /// A link in a message is shown with what its page says of itself, which the homeserver
    /// fetches; in an encrypted room only once the user has switched that on. The lab's
    /// servers fetch no pages, so the app reaches its server through the lab proxy here,
    /// which answers for it and tells what it was asked. As Android's `LinkTest`.
    func testALinkGetsAPreviewInAnEncryptedRoomOnlyWhenSwitchedOn() async throws {
        let lab = try Lab()
        guard let proxy = labProxy() else { throw XCTSkip("no lab proxy: run the tests through scripts/ios.sh test") }
        // This test's pages alone, answered and counted: classes run side by side through one
        // proxy, and SweepTests asks for a preview of its own at the same time.
        let pages = "/media/preview_url.*glass\\.example\\.org(/|%2[Ff])(smaltino|cobalt)"
        let rule = try await askProxy(proxy, "POST", "/_proxy/rules", [
            "action": "answer", "path": pages,
            "json": ["og:title": "Smaltino, the pigment", "og:description": "Potash glass coloured with cobalt oxide.",
                     "og:site_name": "Glass Notes"],
        ]) as? [String: Any]
        /// How often the server was asked for a preview of this test's pages.
        func asked() async throws -> Int {
            (try await askProxy(proxy, "POST", "/_proxy/log", ["path": pages]) as? [Any])?.count ?? -1
        }
        let before = try await asked()
        let run = Lab.run
        let me = "rik\(run)"
        try await lab.register(me, "rik-secret-1")
        let sem = try await lab.register("sem\(run)", "sem-secret-1", signedIn: true)
        let myId = "@\(me):\(sem.server)"
        let open = "Open shelf \(run)"
        let openId = try await sem.createRoom(named: open, invite: [myId])
        try await sem.send("the shelf is open", to: openId)

        signIn(Lab(through: proxy), me, "rik-secret-1")
        // Whatever the server says of previews: the lab Synapse says it makes none.
        try await previewsSaid(proxy, for: me, nil)

        // A room the server can read: the link gets its preview.
        accept(open, saying: "the shelf is open")
        say("it is all on https://glass.example.org/smaltino, have a look")
        let card = element("link-card")
        XCTAssertTrue(card.waitForExistence(timeout: 30), "the preview of the page")
        XCTAssertTrue(card.label.contains("Smaltino, the pigment"), "the page's title: \(card.label)")
        XCTAssertTrue(card.label.contains("Glass Notes"), "the site's name: \(card.label)")
        XCTAssertTrue(card.label.contains("Potash glass coloured with cobalt oxide."), "what the page says: \(card.label)")
        shot("link")
        let once = try await asked()
        XCTAssertEqual(once, before + 1, "asked once")

        // An encrypted room: no preview, and the server is not asked.
        back()
        let locked = "Locked shelf \(run)"
        _ = try await sem.createSealedRoom(named: locked, invite: [myId])
        expandSection("Invites")
        let accept = app.buttons["accept \(locked)"]
        XCTAssertTrue(accept.waitForExistence(timeout: 60), "the invitation to \(locked)")
        tap(accept, until: element("composer"), "the conversation of \(locked)")
        say("and more on https://glass.example.org/cobalt")
        try await Task.sleep(for: .seconds(3))
        XCTAssertFalse(card.exists, "no preview in an encrypted room")
        let still = try await asked()
        XCTAssertEqual(still, before + 1, "a link from an encrypted room was not shown to the server")

        // Switched on by the user, the encrypted room gets previews too.
        back()
        openSettings("privacy")
        XCTAssertFalse(isOn(toggle("previews")), "off, as it comes")
        flip("previews")
        XCTAssertTrue(showing("On: your homeserver fetches the page of every link").exists, "what that means")
        shot("previews-setting")
        closeAccount()
        tap(app.buttons["room \(locked)"], until: card, "the preview, now that it is allowed")
        XCTAssertTrue(card.label.contains("Smaltino, the pigment"), card.label)
        let twice = try await asked()
        XCTAssertEqual(twice, before + 2, "asked for the second link")
        if let id = rule?["id"] { _ = try await askProxy(proxy, "DELETE", "/_proxy/rules/\(id)") }
    }

    /// An effect over the conversation: asked for by an emoji in a message or by one of
    /// Element's own messages for it, played as the message arrives, not for what was there
    /// before, and not when switched off. As Android's `EffectsTest`.
    func testAMessagePlaysItsEffectAsItArrives() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "ivy\(run)"
        try await lab.register(me, "ivy-secret-1")
        let jon = try await lab.register("jon\(run)", "jon-secret-1", signedIn: true)
        let myId = "@\(me):\(jon.server)"
        let room = "Party \(run)"
        let roomId = try await jon.createRoom(named: room, invite: [myId])
        try await jon.send("an old 🎉 from before", to: roomId)

        // (An effect cannot be caught while it moves: the app tells which were played.)
        app.launchArguments.append("--tell-effects")
        signIn(lab, me, "ivy-secret-1")
        accept(room, saying: "an old 🎉 from before")
        let played = element("effects-played")
        XCTAssertTrue(played.waitForExistence(timeout: 10), "what was played, told")
        try await Task.sleep(for: .seconds(2))
        XCTAssertEqual(played.label, "", "nothing plays for what was there before")

        // Jon's 🎉 as it arrives: confetti over the messages.
        try await jon.send("well done 🎉", to: roomId)
        try await eventually("confetti") { played.label == "confetti" }
        shot("effect-confetti")
        // One of her own, sent from here.
        say("Happy birthday 🎈")
        try await eventually("balloons") { played.label == "confetti,balloons" }
        shot("effect-balloons")
        // One of Element's own messages for an effect: its words are shown, and it plays.
        try await jon.sendEvent("m.room.message", ["msgtype": "io.element.effect.snowfall", "body": "let it snow"], to: roomId)
        XCTAssertTrue(message("let it snow").waitForExistence(timeout: 30), "the words of Element's message")
        try await eventually("snow") { played.label == "confetti,balloons,snow" }

        // Switched off in the settings: nothing plays.
        back()
        openSettings("conversations")
        XCTAssertTrue(isOn(toggle("effects")), "on, as it comes")
        flip("effects")
        closeAccount()
        tap(app.buttons["room \(room)"], until: message("let it snow"), "the conversation again")
        try await jon.send("more 🫧", to: roomId)
        XCTAssertTrue(message("more 🫧").waitForExistence(timeout: 30), "the bubbles' message")
        try await Task.sleep(for: .seconds(2))
        XCTAssertEqual(played.label, "confetti,balloons,snow", "nothing plays while effects are off")
    }

    /// Going back through a conversation, the day of what is at the top shows while the
    /// reader moves, and goes when they stop: "Today" over what was said today, and a day
    /// later "Yesterday" over the same messages. As Android's `goingBackShowsTheDay`.
    func testGoingBackShowsTheDay() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "eve\(run)"
        try await lab.register(me, "eve-secret-1")
        let fay = try await lab.register("fay\(run)", "fay-secret-1", signedIn: true)
        let myId = "@\(me):\(fay.server)"
        let room = "Days \(run)"
        let roomId = try await fay.createRoom(named: room, invite: [myId])
        for n in 1...60 { try await fay.send("line \(n) of the day", to: roomId) }

        signIn(lab, me, "eve-secret-1")
        accept(room, saying: "line 60 of the day")
        let chip = element("day-chip")
        // Whether the day shows with `word` while she goes back. (It is there for a moment and
        // a half after she stops: looked for with its word in one look, and if that look came
        // too late, after going back a little further.)
        func shows(_ word: String) -> Bool {
            let day = app.descendants(matching: .any)
                .matching(NSPredicate(format: "identifier == 'day-chip' AND label == %@", word)).firstMatch
            for _ in 0..<4 {
                goBack(times: 1)
                if day.waitForExistence(timeout: 2) { return true }
            }
            return false
        }

        // Going back through today, the day shows as any other does: "Today". (It showed
        // nothing there once, which looked the same as its not working.)
        goBack()
        XCTAssertFalse(inSight(message("line 60 of the day")), "further up")
        XCTAssertTrue(shows("Today"), "today over what was said today")
        shot("day-label-today")
        XCTAssertTrue(chip.waitForNonExistence(timeout: 15), "today gone again")

        // A day later (the app is told so as it starts) the same messages were said
        // yesterday: the day shows while she goes back, and goes when she stops.
        app.terminate()
        app.launchArguments = ["--mute", "--a-day-later"]
        app.launch()
        XCTAssertTrue(message("line 60 of the day").waitForExistence(timeout: 60), "the conversation that was open, after a new start")
        XCTAssertTrue(shows("Yesterday"), "the day over the conversation")
        shot("day-chip")
        XCTAssertTrue(chip.waitForNonExistence(timeout: 15), "the day gone again")
    }

    /// A conversation open as the app starts anew opens at its latest message, and stays there
    /// while the messages before it come back from what was kept, page after page. As one
    /// opened, older messages that came in above it before it stood at its end were taken for
    /// a place being read further up, which was gone to again half a second later, after more
    /// pages had come in: the conversation stood a page and more above its latest
    /// (`PlaceHeld`, `testGoingBackShowsTheDay`, 23 December 2026). Eight new starts, each
    /// after going back a little, as there.
    func testAConversationOpenAtANewStartStaysAtItsLatest() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "gil\(run)"
        try await lab.register(me, "gil-secret-1")
        let hal = try await lab.register("hal\(run)", "hal-secret-1", signedIn: true)
        let room = "Pages \(run)"
        let roomId = try await hal.createRoom(named: room, invite: ["@\(me):\(hal.server)"])
        for n in 1...60 { try await hal.send("page \(n) of the book", to: roomId) }

        signIn(lab, me, "gil-secret-1")
        accept(room, saying: "page 60 of the book")
        // Back to its start, so that every page of it is kept for the new starts.
        let start = message("page 1 of the book")
        for _ in 0..<15 where !start.exists { goBack(by: 0.8, times: 2) }
        XCTAssertTrue(start.waitForExistence(timeout: 30), "the start of the conversation")
        let latest = message("page 60 of the book")
        for turn in 1...8 {
            goBack(times: 1)
            app.terminate()
            app.launchArguments = ["--mute"]
            app.launch()
            XCTAssertTrue(latest.waitForExistence(timeout: 60), "\(turn): the conversation, after a new start")
            // (What was said before comes back within a second or two of its opening.)
            try await Task.sleep(for: .seconds(3))
            XCTAssertTrue(inSight(latest), "\(turn): at its latest message, after a new start")
        }
    }

    /// Moved up from the end of a conversation, a button in the corner leads back down to its
    /// latest message, and counts what others say meanwhile; at the end there is none. It
    /// stands over the messages, above the box. As Android's `SearchTest` (its way down) and
    /// the web's `.jump-latest`.
    func testAButtonInTheCornerLeadsDownToTheLatestAndCountsWhatCame() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "lia\(run)"
        try await lab.register(me, "lia-secret-1")
        let kas = try await lab.register("kas\(run)", "kas-secret-1", signedIn: true)
        let room = "Shelves \(run)"
        let roomId = try await kas.createRoom(named: room, invite: ["@\(me):\(kas.server)"])
        for n in 1...30 { try await kas.send("shelf \(n) is full", to: roomId) }

        signIn(lab, me, "lia-secret-1")
        accept(room, saying: "shelf 30 is full")
        let jump = app.buttons["jump-latest"]
        let latest = message("shelf 30 is full")
        still(latest)
        XCTAssertTrue(inSight(latest), "at the latest")
        XCTAssertFalse(jump.exists, "no way down at the end")

        // Further up, the way down is there, with nothing counted on it yet.
        goBack()
        XCTAssertTrue(jump.waitForExistence(timeout: 10), "the way down to the latest")
        XCTAssertFalse(inSight(latest), "further up")
        XCTAssertEqual(jump.label, "Jump to the latest message", "nothing counted yet")
        let composer = element("composer")
        XCTAssertLessThanOrEqual(jump.frame.maxY, composer.frame.minY, "above the box, not over it")

        // What Kas says meanwhile comes in below, and is counted on it.
        try await kas.send("shelf 31 is full", to: roomId)
        try await kas.send("shelf 32 is full", to: roomId)
        try await eventually("two counted") { jump.label == "Jump to the latest message, 2 unread" }
        shot("jump-latest")
        XCTAssertFalse(inSight(message("shelf 32 is full")), "what came, below what is in sight")

        // It leads down to the latest, and goes.
        jump.tap()
        XCTAssertTrue(jump.waitForNonExistence(timeout: 10), "the way down gone")
        try await eventually("at the latest") { inSight(message("shelf 32 is full")) }
        shot("jump-latest-down")

        // The keyboard coming up for the box leaves her at the latest: no way down then.
        notNowToSavingThePassword(seconds: 0)
        composer.tap()
        XCTAssertTrue(app.keyboards.firstMatch.waitForExistence(timeout: 10), "the keyboard")
        try await Task.sleep(for: .seconds(2))
        XCTAssertTrue(inSight(message("shelf 32 is full")), "the latest, over the keyboard")
        XCTAssertFalse(jump.exists, "no way down at the end, with the keyboard up")
    }

    /// What comes in above or below while the reader is further up moves nothing of what she
    /// reads: the conversation moves by her hand alone as older messages load above it, and
    /// where she stops, the messages on her screen stand where they stood (to 2 points), also
    /// as three come in under the end, out of sight; a screen or so up, and several. At the
    /// end, what comes is followed: the latest stands in sight over the box. As the web's "a
    /// message that comes while older ones load leaves what is read where it is" and
    /// Android's list, which keeps the row it shows.
    func testWhatComesAboveOrBelowLeavesWhatIsReadWhereItIs() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "ada\(run)"
        try await lab.register(me, "ada-secret-1")
        let rob = try await lab.register("rob\(run)", "rob-secret-1", signedIn: true)
        let room = "Log \(run)"
        let roomId = try await rob.createRoom(named: room, invite: ["@\(me):\(rob.server)"])
        // (Numbered with three digits: "line 7 of" is not found in "line 17 of".)
        func line(_ n: Int) -> String { String(format: "line %03d of the log", n) }
        let said = 150
        for n in 1...said { try await rob.send(line(n), to: roomId) }

        signIn(lab, me, "ada-secret-1")
        accept(room, saying: line(said))
        still(message(line(said)))
        let jump = app.buttons["jump-latest"]
        let beginning = showing("This is the beginning of the conversation.")
        /// What was on screen at each look, for a message where she did not stop as asked.
        var went: [String] = []
        /// Whether the last look found no message at all, in sight or not.
        var emptied = false
        /// The messages wholly on screen, under the bar and over the box, from the top down:
        /// their numbers and where they stand. (From one look at all of the screen: every
        /// message loaded is among what XCTest sees, a hundred and more, and they change as
        /// they are looked at one by one.)
        func onScreen() -> [(n: Int, frame: CGRect)] {
            let bar = app.navigationBars.firstMatch.frame.maxY
            let box = element("composer").frame.minY
            var shown: [(n: Int, frame: CGRect)] = []
            var loaded: [Int] = []
            func look(_ node: any XCUIElementSnapshot) {
                if node.identifier == "message" {
                    if let found = node.label.range(of: #"line \d{3} of the log"#, options: .regularExpression),
                       let n = Int(node.label[found].dropFirst(5).prefix(3)) {
                        loaded.append(n)
                    }
                    let frame = node.frame
                    if frame.minY >= bar + 60, frame.maxY <= box - 20,
                       let found = node.label.range(of: #"line \d{3} of the log"#, options: .regularExpression),
                       let n = Int(node.label[found].dropFirst(5).prefix(3)) {
                        shown.append((n, frame))
                    }
                    return
                }
                node.children.forEach(look)
            }
            do {
                look(try app.snapshot())
            } catch {
                went.append("no look: \(error)")
            }
            shown.sort { $0.frame.minY < $1.frame.minY }
            emptied = loaded.isEmpty
            went.append((shown.isEmpty ? "none" : "\(shown[0].n)-\(shown[shown.count - 1].n)")
                        + " of \(loaded.min() ?? 0)-\(loaded.max() ?? 0)")
            return shown
        }
        var came = said
        /// Up, a little at a time, until the lowest message wholly in sight is `back` or more
        /// before the latest, and never to the top of the conversation: there she stops and
        /// reads. Three come in below, out of sight: they are counted on the way down, and the
        /// messages on her screen stand where they stood.
        func stopsAndReads(_ back: Int, by step: Double, _ name: String) async throws {
            var shown = onScreen()
            // Each move is her hand's: a few lines (older messages load meanwhile, above).
            for _ in 0..<40 where (shown.last?.n ?? came) > came - back {
                let before = shown.last?.n
                goBack(by: step, times: 1)
                shown = onScreen()
                // (Seen once in a dozen runs, on 25 December 2026: nothing in the conversation from
                // one move to the next, nor after thirty more. Here is what there was then.)
                if emptied { shown = onScreen() }
                if emptied {
                    shot("emptied-\(name)")
                    let tree = XCTAttachment(string: app.debugDescription)
                    tree.name = "emptied-\(name)-tree"
                    tree.lifetime = .keepAlways
                    add(tree)
                    return XCTFail("\(name): the conversation is empty: \(went)")
                }
                if let before, let now = shown.last?.n {
                    XCTAssertLessThanOrEqual(before - now, 12, "\(name): moved by her hand alone, a few lines a move: \(went)")
                }
            }
            XCTAssertTrue(jump.waitForExistence(timeout: 10), "\(name): up from the end, with the way down")
            shown = onScreen()
            guard let top = shown.first, let low = shown.last, top.n < low.n else {
                return XCTFail("\(name): no messages on screen to watch: \(went)")
            }
            XCTAssertLessThanOrEqual(low.n, came - back, "\(name): up from the end, line \(low.n) the lowest in sight: \(went)")
            XCTAssertFalse(inSight(beginning), "\(name): not at the top of the conversation")
            // Where she stops, it stays, as older messages load above.
            try await Task.sleep(for: .seconds(3))
            let topStill = message(line(top.n)).frame, lowStill = message(line(low.n)).frame
            XCTAssertEqual(topStill.minY, top.frame.minY, accuracy: 2,
                           "\(name): the top message (line \(top.n)) where she stopped: \(top.frame), now \(topStill): \(went)")
            XCTAssertEqual(lowStill.minY, low.frame.minY, accuracy: 2,
                           "\(name): the lowest (line \(low.n)) where she stopped: \(low.frame), now \(lowStill): \(went)")
            went = []
            shot("below-\(name)-before")
            for n in (came + 1)...(came + 3) { try await rob.send(line(n), to: roomId) }
            came += 3
            try await eventually("\(name): three counted") { jump.label == "Jump to the latest message, 3 unread" }
            try await Task.sleep(for: .seconds(1))
            shot("below-\(name)-after")
            let topNow = message(line(top.n)).frame, lowNow = message(line(low.n)).frame
            XCTAssertEqual(topNow.minY, top.frame.minY, accuracy: 2,
                           "\(name): the top message (line \(top.n)) where it stood: \(top.frame), now \(topNow)")
            XCTAssertEqual(lowNow.minY, low.frame.minY, accuracy: 2,
                           "\(name): the lowest (line \(low.n)) where it stood: \(low.frame), now \(lowNow)")
            XCTAssertFalse(inSight(message(line(came))), "\(name): what came, out of sight below")
            // (Down again, for the next: the count starts anew at the end.)
            // The accessibility button includes the corners of its touch target.
            jump.coordinate(withNormalizedOffset: CGVector(dx: 0.1, dy: 0.1)).tap()
            XCTAssertTrue(jump.waitForNonExistence(timeout: 10), "\(name): the way down gone")
            try await eventually("\(name): at the latest") { inSight(message(line(came))) }
        }
        // A little way up, a screen or so; and far up, several screens.
        try await stopsAndReads(10, by: 0.1, "near")
        try await stopsAndReads(50, by: 0.25, "far")

        // At the end, what comes is followed: in sight, over the box.
        try await rob.send(line(came + 1), to: roomId)
        let latest = message(line(came + 1))
        XCTAssertTrue(latest.waitForExistence(timeout: 30), "what came at the end")
        still(latest)
        shot("below-followed")
        XCTAssertTrue(inSight(latest), "what came at the end, followed")
        XCTAssertLessThanOrEqual(latest.frame.maxY, element("composer").frame.minY, "over the box")
        XCTAssertFalse(jump.exists, "no way down at the end")
    }

    /// Older messages that come while the reader's finger draws the conversation down move
    /// nothing under it: what she reads goes as far as her finger went, and the older messages
    /// stand above it once she lets go. (Where they came in under the finger, the place read was
    /// lost: iOS puts a conversation that is being drawn back where the finger has it.)
    func testOlderMessagesWaitForTheFinger() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "ada\(run)"
        try await lab.register(me, "ada-secret-1")
        let rob = try await lab.register("rob\(run)", "rob-secret-1", signedIn: true)
        let room = "Log \(run)"
        let roomId = try await rob.createRoom(named: room, invite: ["@\(me):\(rob.server)"])
        func line(_ n: Int) -> String { String(format: "line %03d of the log", n) }
        let said = 300
        for n in 1...said { try await rob.send(line(n), to: roomId) }

        // Each page is on its way for longer than the reader stands still between two, and
        // another comes right behind it, while the place read is still being held for the first.
        app.launchEnvironment["SMALTINO_OLDER_LATE"] = "3"
        app.launchEnvironment["SMALTINO_OLDER_TWICE"] = "1"
        signIn(lab, me, "ada-secret-1")
        accept(room, saying: line(said))
        still(message(line(said)))

        /// Every message loaded: its number and where it stands. (From one look at the screen.)
        func loaded() throws -> [Int: CGRect] {
            var all: [Int: CGRect] = [:]
            func look(_ node: any XCUIElementSnapshot) {
                if node.identifier == "message" {
                    if let found = node.label.range(of: #"line \d{3} of the log"#, options: .regularExpression),
                       let n = Int(node.label[found].dropFirst(5).prefix(3)) { all[n] = node.frame }
                    return
                }
                node.children.forEach(look)
            }
            look(try app.snapshot())
            return all
        }
        let window = app.windows.firstMatch
        let height = window.frame.height
        // Up and up. Of the times that a page came while her finger was on the way, each is
        // looked at: the drag takes four seconds, and a page three.
        var went: [String] = []
        var under = 0
        for _ in 0..<14 where under < 3 {
            let before = try loaded()
            guard let first = before.keys.min(), first > 1 else { break }
            // (The middle of the screen: on it before and after.)
            guard let reads = before.filter({ $0.value.midY > height * 0.3 && $0.value.midY < height * 0.5 }).max(by: { $0.key < $1.key }) else {
                XCTFail("no message in the middle of the screen: \(went)")
                return
            }
            // (No further than what is loaded goes: there the finger draws on alone.)
            let way = min(height * 0.25, app.navigationBars.firstMatch.frame.maxY - (before[first]?.minY ?? 0))
            let from = CGVector(dx: 0.5, dy: 0.35), to = CGVector(dx: 0.5, dy: 0.6)
            window.coordinate(withNormalizedOffset: from)
                .press(forDuration: 0.05, thenDragTo: window.coordinate(withNormalizedOffset: to),
                       withVelocity: XCUIGestureVelocity(rawValue: height * 0.25 / 4), thenHoldForDuration: 0.3)
            let after = try loaded()
            let came = (after.keys.min() ?? first) < first
            guard let now = after[reads.key] else {
                XCTFail("line \(reads.key) went out of what is loaded: \(went)")
                return
            }
            let moved = now.minY - reads.value.minY
            went.append("line \(reads.key) by \(Int(moved)) of \(Int(way))\(came ? ", older ones came: from \(first) to \(after.keys.min() ?? 0)" : "")")
            // (Less than the finger went by what it takes a finger to begin; nothing where the
            // conversation's top was reached.)
            XCTAssertLessThanOrEqual(moved, height * 0.25 + 8, "what is read goes with the finger: \(went)")
            XCTAssertGreaterThanOrEqual(moved, came ? way - 40 : -2, "what is read goes with the finger: \(went)")
            if came { under += 1 }
        }
        shot("older-waited")
        note("older messages under the finger: \(went)")
        XCTAssertGreaterThanOrEqual(under, 2, "older messages came while the finger was on its way: \(went)")
    }

    /// Touches the bar of what is pinned and the way up to what is new near the edges where
    /// they meet: a touch in the middle of either would miss their touch areas overlapping.
    /// Each is touched over 44 points however small it is drawn (`touchArea()`, half of what
    /// it lacks above and below its frame), and those areas are apart. The pinned list opens
    /// and closes again without moving either or the conversation; then the way up is touched.
    private func openPinThenJump(_ pin: XCUIElement, _ jump: XCUIElement, latest: XCUIElement,
                                 expecting text: String, shotName: String) async throws {
        try await eventually("both ways and the latest message in sight") {
            inSight(pin) && pin.isEnabled && inSight(jump) && jump.isEnabled && inSight(latest)
        }
        still(latest)
        let bar = pin.frame, up = jump.frame, end = latest.frame
        let window = app.windows.firstMatch.frame
        let below = max(0, 44 - bar.height) / 2
        let above = max(0, 44 - up.height) / 2
        let gap = up.minY - above - (bar.maxY + below)
        note("\(shotName) pin=\(bar) unread=\(up) gap=\(gap) latest=\(end)")
        XCTAssertTrue(window.contains(bar) && window.contains(up))
        XCTAssertGreaterThanOrEqual(bar.height, 44, "the pinned bar as high as its touch area")
        XCTAssertGreaterThanOrEqual(gap, -0.1, "the two touch areas apart")
        XCTAssertTrue(pinnedBarCounts(1), "the one pinned message in the bar")
        XCTAssertEqual(jump.label, "Jump to first unread")

        // A point inside the foot of the bar's touch area.
        under(pin, by: bar.height / 2 + below - 1).tap()
        let list = app.buttons.matching(identifier: "pinned-message")
        let close = app.buttons["pinned-close"]
        try await eventually("the pinned message and a way to close the list") {
            list.count == 1 && inSight(list.firstMatch) && list.firstMatch.label.contains(text) && inSight(close)
        }
        shot(shotName)
        close.tap()
        XCTAssertTrue(close.waitForNonExistence(timeout: 10), "the list closed")
        try await eventually("the same conversation after closing the list") {
            inSight(pin) && pin.isEnabled && inSight(jump) && jump.isEnabled && inSight(latest)
        }
        still(latest)
        standsStill(pin, at: bar, "the pinned bar stayed in place")
        standsStill(jump, at: up, "the way up stayed in place")
        standsStill(latest, at: end, "opening the pins did not scroll the conversation")
        // A point inside the top of the way up's touch area.
        under(jump, by: 1 - above - up.height / 2).tap()
    }

    /// At AX2 the way up has its own row below the pinned bar. A touch must give
    /// that space back to the conversation and leave the right messages in sight.
    func testAtAX2TheUnreadButtonBelowThePinLeadsToTheFirstNewMessage() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "ida\(run)"
        let ida = try await lab.register(me, "ida-secret-1", signedIn: true)
        let ole = try await lab.register("ole\(run)", "ole-secret-1", signedIn: true)
        let room = "Clay \(run)"
        let roomId = try await ole.createRoom(named: room, invite: [ida.userId])
        try await ida.join(roomId)
        let pin = try await ole.send("Kiln times", to: roomId)
        try await ole.setState("m.room.pinned_events", ["pinned": [pin]], in: roomId)
        let read = try await ole.send("Last read", to: roomId)
        app.launchArguments += ["-UIPreferredContentSizeCategoryName", "UICTContentSizeCategoryAccessibilityL"]
        signIn(lab, me, "ida-secret-1")
        let row = app.buttons["room \(room)"]
        let before = message("Last read")
        let pinned = app.buttons["pinned-open"]
        tap(row, until: before, "the conversation")
        try await eventually("Ida has read to the end of the pinned conversation") { inSight(pinned) && inSight(before) }
        back()
        try await eventually("where Ida left, at the server") { await ida.leftAt(in: roomId) == read }
        try await eventually("caught up in Ida's room list") {
            guard row.exists else { return false }
            let label = row.label
            return label.contains("Last read") && !label.contains(" unread")
        }

        // Distinct words: a query for number 1 alone could match number 10.
        try await ole.send("First new", to: roomId)
        for n in 1...14 { try await ole.send("Later batch \(n)", to: roomId) }
        try await ole.send("Final batch", to: roomId)
        // Opening during a partial sync could put the new line in sight and
        // dismiss the unread button before the last messages arrive.
        try await eventually("all 16 messages in Ida's room list", seconds: 60) {
            guard row.exists else { return false }
            let label = row.label
            return label.contains("Final batch") && label.contains("16 unread")
        }
        let first = message("First new"), last = message("Final batch")
        let jump = app.buttons["jump-unread"], line = element("new-line")
        let messages = app.scrollViews.containing(.any, identifier: "message").firstMatch
        let composer = element("composer")
        let window = app.windows.firstMatch.frame
        tap(row, until: last, "at the latest message")

        // A failed guard used to hide all later measurements. Keep the actual bounds
        // and each comparison, including the scroll view's own frame before clipping.
        struct Reading {
            let bounds: [(String, CGRect)]
            let checks: [(String, Bool)]
            let tracked: [CGRect]
            var priorPassed = false
            var same = false

            var nonempty: Bool { !tracked.isEmpty && tracked.allSatisfy { !$0.isEmpty } }
            var passed: Bool { nonempty && checks.allSatisfy { $0.1 } }

            func report(_ phase: String) -> String {
                let boxes = bounds.map { name, rect in name + "=" + (rect.isNull ? "none" : "\(rect)") }
                let results = checks.map { "\($0.0)=\($0.1)" }
                return "jump-ax2-\(phase) " + (boxes + results).joined(separator: " ")
                    + " nonempty=\(nonempty) passed=\(passed) priorPassed=\(priorPassed) same=\(same)"
            }
        }

        func observeBounds(top: CGFloat?) -> Reading {
            // As in inSight, an element must exist and be hittable. Never ask an
            // absent element for its frame. A missing element is distinct from a zero rect.
            func position(_ item: XCUIElement) -> (CGRect, Bool) {
                guard item.exists else { return (.null, false) }
                return (item.frame, item.isHittable)
            }
            // Edges that touch can differ by a rounding error in the frames XCTest reports
            // (207.33333333333334 against 207.33333333333326): allow a tenth of a point.
            func atOrAbove(_ edge: CGFloat, _ next: CGFloat) -> Bool { edge <= next + 0.1 }
            let (bar, pinSeen) = position(pinned)
            let hasJump = jump.exists
            let up = hasJump ? jump.frame : CGRect.null
            let (end, lastSeen) = position(last)
            let (old, beforeSeen) = position(before)
            let (mark, lineSeen) = position(line)
            let (new, firstSeen) = position(first)
            let navigation = app.navigationBars.firstMatch
            let nav = navigation.exists ? navigation.frame : .null
            let hasMessages = messages.exists, hasComposer = composer.exists
            let view = hasMessages ? messages.frame : CGRect.null
            let field = hasComposer ? composer.frame : CGRect.null
            let bounds = [("window", window), ("nav", nav), ("pin", bar), ("jump", up), ("messages", view),
                          ("composer", field), ("last", end), ("before", old), ("line", mark), ("first", new)]
            let common = [("pinSeen", pinSeen), ("hasMessages", hasMessages), ("hasComposer", hasComposer),
                          ("pinInWindow", window.contains(bar)), ("belowNav", !nav.isNull && atOrAbove(nav.maxY, bar.minY))]
            if let top {
                let day = element("day-chip")
                let hasDay = day.exists
                let chip = hasDay ? day.frame : CGRect.null
                let checks = [("noJump", !hasJump), ("noDay", !hasDay), ("lastAway", !lastSeen),
                              ("beforeSeen", beforeSeen), ("lineSeen", lineSeen), ("firstSeen", firstSeen),
                              ("reclaimed", view.minY <= top + 1),
                              ("inView", view.intersection(window).contains(old.union(mark).union(new))),
                              ("belowPin", atOrAbove(bar.maxY, old.minY)), ("beforeLine", old.maxY <= mark.minY),
                              ("afterLine", mark.maxY <= new.minY), ("aboveComposer", new.maxY < field.minY)]
                return Reading(bounds: bounds + [("day", chip)], checks: common + checks, tracked: [bar, view, old, mark, new])
            }
            let checks = [("jumpSeen", hasJump && jump.isHittable), ("enabled", hasJump && jump.isEnabled), ("lastSeen", lastSeen),
                          ("beforeAway", !beforeSeen), ("lineAway", !lineSeen), ("firstAway", !firstSeen),
                          ("jumpInWindow", window.contains(up)), ("belowPin", atOrAbove(bar.maxY, up.minY)),
                          ("aboveView", atOrAbove(up.maxY, view.minY)), ("inView", view.intersection(window).contains(end)),
                          ("aboveComposer", end.maxY < field.minY)]
            return Reading(bounds: bounds, checks: common + checks, tracked: [bar, up, view, end])
        }

        // Same deadline, password handling and polling as eventually. Capture a timeout
        // before XCTFail ends the test. Do no logging between a successful read and the tap.
        func settled(top: CGFloat? = nil) async throws -> Reading? {
            let until = Date().addingTimeInterval(30)
            var previous: Reading?, latest: Reading?
            while Date() < until {
                var current = observeBounds(top: top)
                previous = latest
                current.priorPassed = previous?.passed == true
                if let previous, current.nonempty && previous.nonempty {
                    current.same = current.tracked.elementsEqual(previous.tracked) { a, b in
                        a.insetBy(dx: -0.1, dy: -0.1).contains(b) && b.insetBy(dx: -0.1, dy: -0.1).contains(a)
                    }
                }
                if current.passed && current.priorPassed && current.same { return current }
                latest = current
                notNowToSavingThePassword(seconds: 0)
                try await Task.sleep(for: .milliseconds(500))
            }
            if top == nil { shot("jump-ax2-ready-timeout") } else { shot("jump-ax2-landed-timeout") }
            let phase = top == nil ? "ready-timeout" : "landed-timeout"
            let reference = top.map { " top=\($0)" } ?? ""
            if let previous { note(previous.report(phase + "-prior") + reference) }
            if let latest { note(latest.report(phase) + reference) }
            return nil
        }
        guard let ready = try await settled() else {
            return XCTFail("not within 30 s: the unread row below the pin and above the conversation")
        }
        XCTAssertTrue(pinnedBarCounts(1), "the one pinned message in the bar")
        XCTAssertEqual(jump.label, "Jump to first unread")
        let top = jump.frame.minY
        shot("jump-ax2-ready")
        try await openPinThenJump(pinned, jump, latest: last, expecting: "Kiln times", shotName: "jump-ax2-pinned")
        guard let landed = try await settled(top: top) else {
            note(ready.report("ready"))
            return XCTFail("not within 30 s: the read marker between Ida's last read and first new messages, clear of the pin")
        }
        shot("jump-ax2-landed")
        note(ready.report("ready"))
        note(landed.report("landed") + " top=\(top)")
    }

    /// The line above what is new stands where the reader left the conversation, which the
    /// account's server is told as she leaves; a button leads up to it when it is out of
    /// sight, also where it lies further back than what is at hand; and a day's line leads to
    /// the room's beginning and to a day chosen. As the web's "a button leads to the first
    /// unread message" and Android's `aDaysLineGoesToTheBeginningAndToADayChosen`.
    func testAButtonLeadsToWhatIsNewAndADaysLineToADate() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "zoe\(run)"
        // Zoe through the API as well: another device of hers, which is told where she left.
        let zoe = try await lab.register(me, "zoe-secret-1", signedIn: true)
        let yke = try await lab.register("yke\(run)", "yke-secret-1", signedIn: true)
        let room = "Busy \(run)"
        let roomId = try await yke.createRoom(named: room, invite: [zoe.userId])
        try await yke.send("much is said here", to: roomId)

        signIn(lab, me, "zoe-secret-1")
        accept(room, saying: "much is said here")
        say("read up to here")
        var read = ""
        try await eventually("what she said, at the server") {
            guard let found = try await yke.events(in: roomId).first(where: { ($0["content"] as? [String: Any])?["body"] as? String == "read up to here" })
            else { return false }
            read = found["event_id"] as! String
            return true
        }
        try await eventually("sent, as the app knows") { !message("read up to here").label.contains("Sending") }
        let jump = app.buttons["jump-unread"]
        XCTAssertFalse(jump.exists, "nothing new, no way to it")

        // She leaves the conversation: the server is told up to where she read.
        back()
        try await eventually("where she left, at the server") { await zoe.leftAt(in: roomId) == read }

        // Something happens in the room that is not shown (what is pinned there changes):
        // back in it, no line stands at the foot with nothing under it, and nothing leads
        // to it. What is said next, while she looks at the end, she sees come in: no line
        // comes above it.
        try await yke.setState("m.room.pinned_events", ["pinned": [read]], in: roomId)
        try await eventually("the change, at the server") {
            try await yke.events(in: roomId).contains { $0["type"] as? String == "m.room.pinned_events" }
        }
        let line = element("new-line")
        tap(app.buttons["room \(room)"], until: message("read up to here"), "the conversation, with nothing new to see")
        try await Task.sleep(for: .seconds(3))
        XCTAssertFalse(line.exists, "no line above nothing")
        XCTAssertFalse(jump.exists, "and no way to it")
        shot("nothing-new")
        try await yke.send("and one thing more", to: roomId)
        XCTAssertTrue(message("and one thing more").waitForExistence(timeout: 30), "what is said next")
        try await Task.sleep(for: .seconds(3))
        XCTAssertFalse(line.exists, "no line above what she saw come in")

        // She leaves again: up to what she saw come in. A hundred messages come in meanwhile,
        // more than are at hand when she comes back.
        back()
        var seen = ""
        try await eventually("what was said next, at the server") {
            guard let found = try await yke.events(in: roomId).first(where: { ($0["content"] as? [String: Any])?["body"] as? String == "and one thing more" })
            else { return false }
            seen = found["event_id"] as! String
            return true
        }
        try await eventually("where she left now, at the server") { await zoe.leftAt(in: roomId) == seen }
        for n in 1...100 { try await yke.send("news \(n) of a hundred", to: roomId) }
        let latest = message("news 100 of a hundred")
        tap(app.buttons["room \(room)"], until: latest, "the conversation, at its latest")
        XCTAssertTrue(jump.waitForExistence(timeout: 30), "the way to what is new")
        XCTAssertFalse(inSight(message("and one thing more")), "where she left is far up")
        let pinned = app.buttons["pinned-open"]
        XCTAssertTrue(pinned.waitForExistence(timeout: 60), "the bar of what is pinned")
        still(pinned)
        shot("jump-unread")
        XCTAssertGreaterThanOrEqual(jump.frame.minY, pinned.frame.maxY, "the way up stands below the pinned bar")
        XCTAssertTrue(inSight(pinned) && inSight(jump), "both ways can be touched")
        // Its arrow a drawing before the words, not a glyph in them.
        looks(jump.label == "Jump to first unread", "the way to what is new, in words without a glyph: \(jump.label)")

        // The pinned bar and the button, each touched near the edge where they meet. The
        // button opens the room where she left: the line stands under the last message she
        // saw, with the first new one under it.
        try await openPinThenJump(pinned, jump, latest: latest, expecting: "read up to here", shotName: "jump-unread-pinned")
        XCTAssertTrue(element("to-latest").waitForExistence(timeout: 60), "the room, opened where she left")
        try await eventually("where she left, in sight") { inSight(message("and one thing more")) }
        try await eventually("the line above what is new") { inSight(line) }
        XCTAssertTrue(inSight(message("news 1 of a hundred")), "the first new message under it")
        XCTAssertLessThan(message("and one thing more").frame.midY, line.frame.midY, "the line stands under what she saw last")
        XCTAssertLessThan(line.frame.midY, message("news 1 of a hundred").frame.midY, "and over what is new")
        XCTAssertFalse(jump.exists, "the way to it gone, once it was seen")
        // Far above the latest, but a part of the room has its own way back, under it: no
        // button in the corner, as on Android and the web.
        XCTAssertFalse(app.buttons["jump-latest"].exists, "no way down in the corner of a part of the room")
        shot("new-line")

        // A day's line leads to other days: the room's beginning, and a day chosen (today,
        // whose first event is the room's start).
        let day = app.buttons["day-line"]
        XCTAssertTrue(day.waitForExistence(timeout: 10), "the day's line")
        tap(day, until: app.buttons["The beginning"], "where to go from a day's line")
        XCTAssertTrue(app.buttons["Yesterday"].exists && app.buttons["A week ago"].exists && app.buttons["A month ago"].exists
            && app.buttons["Choose a date…"].exists, "the other ways")
        shot("go-to-date")
        app.buttons["The beginning"].tap()
        try await eventually("the room's start") { inSight(showing("created the room")) }
        XCTAssertFalse(element("toast").exists, "nothing went wrong")
        tap(day, until: app.buttons["Choose a date…"], "where to go, again")
        app.buttons["Choose a date…"].tap()
        let go = app.buttons["date-go"]
        XCTAssertTrue(go.waitForExistence(timeout: 10), "the day to choose")
        shot("choose-a-date")
        go.tap()
        XCTAssertTrue(go.waitForNonExistence(timeout: 10), "the choice gone")
        try await eventually("the room's start again") { inSight(showing("created the room")) }
        XCTAssertFalse(element("toast").exists, "nothing went wrong with the day chosen")

        // Back at the latest, she leaves again; twenty more come in, which are at hand when
        // she is back: the button brings the line into view where it is, and is gone.
        tap(app.buttons["to-latest"], until: latest, "the latest again")
        back()
        var newest = ""
        try await eventually("the latest, at the server") {
            guard let found = try await yke.events(in: roomId).first(where: { ($0["content"] as? [String: Any])?["body"] as? String == "news 100 of a hundred" })
            else { return false }
            newest = found["event_id"] as! String
            return true
        }
        try await eventually("where she left this time, at the server") { await zoe.leftAt(in: roomId) == newest }
        for n in 1...20 { try await yke.send("late \(n) of twenty", to: roomId) }
        tap(app.buttons["room \(room)"], until: message("late 20 of twenty"), "the conversation, at its latest again")
        XCTAssertTrue(jump.waitForExistence(timeout: 30), "the way to what is new, again")
        XCTAssertFalse(inSight(line), "the line is further up")
        XCTAssertFalse(element("to-latest").exists, "the room as it goes on")
        jump.tap()
        try await eventually("the line, brought into view") { inSight(line) }
        XCTAssertTrue(inSight(message("late 1 of twenty")), "the first new message under it")
        XCTAssertTrue(jump.waitForNonExistence(timeout: 10), "the way to it gone")
        XCTAssertFalse(element("to-latest").exists, "still the room as it goes on")
        shot("new-line-at-hand")
    }

    /// Paragraphs, lists and quotes in a message keep the distances Element has: 16 points
    /// under each, 4 between the things of a list, none under the last. Measured as how
    /// much higher such a message is than two lines of words.
    func testParagraphsListsAndQuotesKeepTheirDistances() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "ned\(run)"
        try await lab.register(me, "ned-secret-1")
        let hal = try await lab.register("hal\(run)", "hal-secret-1", signedIn: true)
        let myId = "@\(me):\(hal.server)"
        let room = "Notes \(run)"
        let roomId = try await hal.createRoom(named: room, invite: [myId])
        try await hal.send("four ways to write two lines", to: roomId)
        try await hal.send("beta one\nbeta two", html: "beta one<br>beta two", to: roomId)
        try await hal.send("alpha one\n\nalpha two", html: "<p>alpha one</p>\n<p>alpha two</p>\n", to: roomId)
        try await hal.send("gamma one\ngamma two", html: "<ul>\n<li>gamma one</li>\n<li>gamma two</li>\n</ul>\n", to: roomId)
        try await hal.send("delta one\ndelta two", html: "<blockquote>\n<p>delta one</p>\n</blockquote>\n<p>delta two</p>\n", to: roomId)

        signIn(lab, me, "ned-secret-1")
        accept(room, saying: "delta one")
        let lines = message("beta one").frame.height
        let paragraphs = message("alpha one").frame.height
        let list = message("gamma one").frame.height
        let quote = message("delta one").frame.height
        shot("distances")
        XCTAssertGreaterThan(lines, 40, "two lines of words")
        XCTAssertEqual(paragraphs - lines, 16, accuracy: 1.5, "under a paragraph")
        XCTAssertEqual(list - lines, 4, accuracy: 1.5, "between the things of a list")
        XCTAssertEqual(quote - lines, 16, accuracy: 1.5, "under a quote")
    }

    /// The conversation stands still while someone starts and stops typing and while a word
    /// of what was done shows over its foot, with a link's preview and a reaction in it.
    /// Pictures of it all, by day and by night. As the web's and Android's tests of the same.
    func testTheConversationStandsStillWhileSomeoneTypesAndAWordShows() async throws {
        let lab = try Lab()
        guard let proxy = labProxy() else { throw XCTSkip("no lab proxy: run the tests through scripts/ios.sh test") }
        let run = Lab.run
        let me = "una\(run)"
        try await lab.register(me, "una-secret-1")
        let tam = try await lab.register("tam\(run)", "tam-secret-1", signedIn: true)
        // The page's picture is one at the server, which its preview names. (Answered for
        // this page alone: another test answers for its own.)
        let uploaded = try await lab.bytes("POST", "/_matrix/media/v3/upload?filename=kiln.png",
                                           pngOf(.systemOrange, width: 112, height: 112), type: "image/png", token: tam.token)
        let picture = (try JSONSerialization.jsonObject(with: uploaded) as? [String: Any])?["content_uri"] as! String
        let rule = try await askProxy(proxy, "POST", "/_proxy/rules", [
            "action": "answer", "path": "/media/preview_url.*still\\.example\\.org",
            "json": ["og:title": "Cobalt glass, fired slowly", "og:description": "How a kiln cools without cracking the glaze.",
                     "og:site_name": "Kiln Notes", "og:image": picture, "og:image:width": 112, "og:image:height": 112],
        ]) as? [String: Any]
        let room = "Still \(run)"
        let roomId = try await tam.createRoom(named: room, invite: ["@\(me):\(tam.server)"])
        let target = try await tam.send("the kiln is cooling", to: roomId)
        let link = try await tam.send("the notes are on https://still.example.org/cobalt", to: roomId)
        try await tam.react(to: link, with: "🔥", in: roomId)
        try await tam.send("and the lid stays on until morning", to: roomId)
        // (She may pin messages: what could not be done is said below.)
        try await tam.promote("@\(me):\(tam.server)", in: roomId)

        signIn(Lab(through: proxy), me, "una-secret-1")
        try await previewsSaid(proxy, for: me, nil)
        accept(room, saying: "and the lid stays on until morning")
        let said = message("and the lid stays on until morning")
        XCTAssertTrue(element("link-card").waitForExistence(timeout: 30), "the preview of the page")
        XCTAssertTrue(element("reaction").waitForExistence(timeout: 30), "the reaction")

        func refusePinChange() async throws -> [String: Any]? {
            try await askProxy(proxy, "POST", "/_proxy/rules", [
                "action": "answer", "method": "PUT", "path": "/state/m\\.room\\.pinned_events", "status": 403, "times": 1,
                "json": ["errcode": "M_FORBIDDEN", "error": "Pinning is not allowed here."],
            ]) as? [String: Any]
        }

        // By day, then by night: the same, and a picture of each.
        for look in ["Light", "Dark"] {
            if look == "Dark" {
                back()
                openSettings("appearance")
                let choices = app.segmentedControls["appearance"]
                reach(choices, "the choice of light or dark")
                choices.buttons[look].tap()
                XCTAssertTrue(choices.buttons[look].isSelected, "\(look), chosen")
                closeAccount()
                tap(app.buttons["room \(room)"], until: said, "the conversation again")
            }
            still(said)
            let place = said.frame

            // Tam types: the line says so above the box, and the conversation stays put.
            try await tam.typing(true, in: roomId)
            let typing = element("typing")
            XCTAssertTrue(typing.waitForExistence(timeout: 30), "Tam typing")
            try await Task.sleep(for: .milliseconds(600))
            standsStill(said, at: place, "the conversation stands still as someone starts typing")

            // A word of what was done, over the foot of the conversation: nothing moves.
            press(message("the kiln is cooling"), until: element("action-permalink"), "a link to a message offered")
            element("action-permalink").tap()
            XCTAssertTrue(showing("Link copied.").waitForExistence(timeout: 30), "word that the link was copied")
            try await Task.sleep(for: .milliseconds(600))
            shot("still-\(look.lowercased())")
            standsStill(said, at: place, "the conversation stands still as a word shows over it")

            // Tam stops, and the word goes by itself: still nothing moves.
            try await tam.typing(false, in: roomId)
            XCTAssertTrue(typing.waitForNonExistence(timeout: 30), "Tam no longer typing")
            XCTAssertTrue(showing("Link copied.").waitForNonExistence(timeout: 15), "the word gone by itself")
            try await Task.sleep(for: .milliseconds(600))
            standsStill(said, at: place, "the conversation stands still as typing stops and the word goes")

            // Something that could not be done (a pin the server refuses): said in the same
            // toast, for a moment, and nothing moves (it was a red line over the messages).
            if look == "Light" {
                let refusal = try await refusePinChange()
                press(message("the kiln is cooling"), until: element("action-pin"), "pinning offered")
                element("action-pin").tap()
                let toast = element("toast")
                XCTAssertTrue(toast.waitForExistence(timeout: 30), "word that it could not be pinned")
                XCTAssertEqual(toast.label, "You do not have permission to pin messages here.")
                try await Task.sleep(for: .milliseconds(600))
                shot("still-refused")
                standsStill(said, at: place, "the conversation stands still as what could not be done is said")
                XCTAssertTrue(toast.waitForNonExistence(timeout: 15), "the word gone by itself")
                if let id = refusal?["id"] { _ = try await askProxy(proxy, "DELETE", "/_proxy/rules/\(id)") }
            }
        }
        // A refusal from the pinned list must be visible on that sheet. The server
        // still has the pin, and removing it succeeds once the refusal is gone.
        press(message("the kiln is cooling"), until: element("action-pin"), "pinning offered again")
        XCTAssertEqual(element("action-pin").label, "Pin")
        element("action-pin").tap()
        let bar = app.buttons["pinned-open"]
        let unpin = app.buttons["pinned-unpin"]
        touch(bar, until: unpin, "now pinned and unpinning offered")
        let refusal = try await refusePinChange()
        unpin.tap()
        let notice = element("pinned-refusal")
        XCTAssertTrue(notice.waitForExistence(timeout: 30), "the refusal over the pinned list")
        XCTAssertEqual(notice.label, "You do not have permission to unpin messages here.")
        still(notice)
        if notice.exists {
            shot("pinned-unpin-refused")
        } else {
            XCTFail("the refusal left the pinned list before its picture")
        }
        let kept = try await tam.pinnedEvents(in: roomId)
        XCTAssertTrue(kept == [target], "the message is still pinned")
        XCTAssertTrue(notice.waitForNonExistence(timeout: 15), "the refusal goes away")
        if let id = refusal?["id"] { _ = try await askProxy(proxy, "DELETE", "/_proxy/rules/\(id)") }
        unpin.tap()
        XCTAssertTrue(element("pinned-none").waitForExistence(timeout: 30), "unpinned on a second try")
        try await eventually("the server keeps no pin") { try await tam.pinnedEvents(in: roomId).isEmpty }
        if let id = rule?["id"] { _ = try await askProxy(proxy, "DELETE", "/_proxy/rules/\(id)") }
    }

    /// The messages end just above the box: at the end of the conversation 24 points from the
    /// latest to the box's edge (the line of who is typing, one line, and the 8 over the box's
    /// row), with no band between them; the line of who is typing comes in that place, over
    /// neither, and moves nothing. As Android's `theMessagesEndJustAboveTheBox` and the web's
    /// "the messages end just above the box". Pictures at the end, typing, and scrolled up.
    func testTheMessagesEndJustAboveTheBox() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "ivo\(run)"
        try await lab.register(me, "ivo-secret-1")
        let tam = try await lab.register("tam\(run)", "tam-secret-1", signedIn: true)
        let room = "Kiln log \(run)"
        let roomId = try await tam.createRoom(named: room, invite: ["@\(me):\(tam.server)"])
        try await tam.send("the log begins", to: roomId)

        // (Joined first, so that the latest is what Tam says after, not the line that says so.)
        signIn(lab, me, "ivo-secret-1")
        accept(room, saying: "the log begins")
        for n in 1...12 { try await tam.send("firing \(n) went to cone 6", to: roomId) }
        try await tam.send("Notes from the pottery workshop. Today we fired the new bowls alongside the glazed tiles "
                           + "from last week. We will open the kiln after the pieces cool overnight.", to: roomId)
        let said = message("Notes from the pottery workshop.")
        XCTAssertTrue(said.waitForExistence(timeout: 30), "the latest")
        let composer = element("composer")
        try await Task.sleep(for: .seconds(1))
        still(said)
        // The foot of the latest: of the row of who has read it, where that is under it.
        let lowest = { ([said.frame.maxY] + self.app.buttons.matching(identifier: "readers").allElementsBoundByIndex
            .map(\.frame.maxY)).max()! }
        // (The box's edge: the box is 48 high while one line of it stands in the row, its
        // words in the middle.)
        let edge = { composer.frame.midY - 24 }
        let foot = lowest()
        let gap = edge() - foot
        shot("composer-gap")

        // Tam types: the line between the latest and the box, over neither; the latest stays.
        let place = said.frame
        try await tam.typing(true, in: roomId)
        let typing = element("typing")
        XCTAssertTrue(typing.waitForExistence(timeout: 30), "Tam typing")
        try await Task.sleep(for: .milliseconds(600))
        shot("composer-gap-typing")
        let line = typing.frame
        // (All the measures in each message, to see where the room goes when one is off.)
        let measures = "the latest \(place), its foot \(foot), the typing line \(line), the box's edge \(edge())"
        XCTAssertLessThanOrEqual(gap, 24 + 1, "from the latest to the box's edge \(gap) points: \(measures)")
        XCTAssertGreaterThanOrEqual(line.minY, foot - 1, "the typing line under the latest: \(measures)")
        XCTAssertLessThanOrEqual(line.maxY, edge() - 8 + 1, "the typing line over the box's row, 8 over its edge: \(measures)")
        standsStill(said, at: place, "the latest stands still as someone starts typing")
        try await tam.typing(false, in: roomId)
        XCTAssertTrue(typing.waitForNonExistence(timeout: 30), "Tam no longer typing")

        // Scrolled up a little: the messages run on down to the box's row (a picture of it).
        goBack(by: 0.1, times: 1)
        try await Task.sleep(for: .milliseconds(600))
        shot("composer-gap-scrolled")
    }

    /// At the end of a conversation the latest message stays whole above the box while the box
    /// grows, a line at a time and with an answer's card over the words, and shrinks again: as
    /// far above the box as before. A message of several lines, sent, ends whole above the box.
    /// Scrolled up, the box growing does not take the reader to the end, and what is read stays
    /// in sight, moved by no more than the box grew. As the web's and Android's tests of the
    /// same: on the web, typed lines once hid the latest messages behind the box (a report from
    /// the owner, December 2026).
    func testTheLatestMessageStaysAboveTheBoxAsItGrowsAndShrinks() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "lea\(run)"
        try await lab.register(me, "lea-secret-1")
        let tem = try await lab.register("tem\(run)", "tem-secret-1", signedIn: true)
        let room = "Glaze book \(run)"
        let roomId = try await tem.createRoom(named: room, invite: ["@\(me):\(tem.server)"])
        try await tem.send("the glaze book begins", to: roomId)

        // (Joined first, so that the latest is what Tem says after, not the line that says so.)
        signIn(lab, me, "lea-secret-1")
        accept(room, saying: "the glaze book begins")
        for n in 1...30 { try await tem.send("Glaze test \(n): the cobalt held at cone 6.", to: roomId) }
        try await tem.send("The last tiles came out of the kiln this morning. The cobalt on the rims ran a little, "
                           + "but the shelf held, and the new clay took the glaze evenly.", to: roomId)
        let latest = message("The last tiles came out of the kiln")
        XCTAssertTrue(latest.waitForExistence(timeout: 30), "the latest")
        XCTAssertTrue(message("Glaze test 30:").waitForExistence(timeout: 30), "the one before it")
        let composer = element("composer")
        let box = element("composer-box")
        /// How far the box's top stands under the foot of `said`: of the row of who has read it,
        /// where that is under it.
        func over(_ said: XCUIElement) -> CGFloat {
            let foot = ([said.frame.maxY] + app.buttons.matching(identifier: "readers").allElementsBoundByIndex.map(\.frame.maxY)).max()!
            return box.frame.minY - foot
        }
        composer.tap()
        composer.typeText("Firing notes, line 1")
        composerHolds("Firing notes, line 1", "one line")
        try await Task.sleep(for: .seconds(1))
        still(latest)
        let start = over(latest)
        XCTAssertGreaterThanOrEqual(start, 0, "the latest whole over the box, \(latest.frame), \(box.frame)")
        let oneLine = box.frame
        /// The latest whole over the box, as far over it as with one line.
        func atEnd(_ what: String) async throws {
            try await eventually("\(what): the latest whole over the box, as far over it as with one line (\(start))", seconds: 10) {
                abs(over(latest) - start) <= 1 && latest.isHittable
            }
        }

        // A line at a time, the box taller with each (up to the most it grows to), then more
        // words on the last line.
        for n in 2...7 {
            composer.typeText("\nFiring notes, line \(n)")
            try await atEnd("\(n) lines")
        }
        composer.typeText(" and the shelf")
        try await atEnd("more words on the seventh line")
        XCTAssertGreaterThanOrEqual(box.frame.height, oneLine.height + 3 * 20, "the box grew: \(box.frame), \(oneLine)")
        shot("composer-grown-at-the-end")

        // An answer's card over the words; then the box emptied to one line under it; then no answer.
        press(message("Glaze test 30:"), until: element("action-reply"), "what can be done with the message")
        element("action-reply").tap()
        XCTAssertTrue(element("drafting").waitForExistence(timeout: 10), "the card of what is answered")
        try await atEnd("answering")
        let written = composer.value as? String ?? ""
        composer.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: (written as NSString).length + 2) + "one line")
        composerHolds("one line", "answering, one line")
        try await atEnd("answering, one line")
        element("draft-cancel").tap()
        XCTAssertTrue(element("drafting").waitForNonExistence(timeout: 10), "no longer answering")
        try await atEnd("no longer answering")

        // Four lines sent: the message whole over the box, which is one line high again.
        let now = composer.value as? String ?? ""
        composer.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: (now as NSString).length + 2)
                          + "Sent notes:\nthe kiln,\nthe cobalt,\nthe shelf.")
        try await atEnd("four lines")
        app.buttons["send"].tap()
        let sent = message("Sent notes:")
        XCTAssertTrue(sent.waitForExistence(timeout: 30), "what was sent")
        try await eventually("sent: the message whole over the box, one line high again", seconds: 10) {
            over(sent) >= -1 && sent.isHittable && abs(box.frame.height - oneLine.height) <= 1
        }

        // Scrolled up: a message in the middle of what is in sight stays in sight as the box
        // grows, moved by no more than the box grew, and what was sent stays out of sight.
        goBack(by: 0.25, times: 2)
        composer.tap()
        try await Task.sleep(for: .seconds(1))
        XCTAssertFalse(inSight(sent), "scrolled up: what was sent out of sight")
        // (Found again by its words: an element bound by its index among the messages is
        // another message once rows come into the list or leave it.)
        let shown = app.descendants(matching: .any).matching(NSPredicate(format: "identifier == 'message' AND label CONTAINS 'Glaze test '"))
            .allElementsBoundByIndex.filter { $0.isHittable }.map { ($0.label, $0.frame) }
        let middle = ((shown.map(\.1.minY).min() ?? 0) + box.frame.minY) / 2
        guard let picked = shown.min(by: { abs($0.1.midY - middle) < abs($1.1.midY - middle) }),
              let words = picked.0.range(of: #"Glaze test \d+:"#, options: .regularExpression).map({ String(picked.0[$0]) }) else {
            return XCTFail("scrolled up: no message in sight")
        }
        let held = message(words)
        still(held)
        let was = held.frame
        let boxWas = box.frame
        composer.typeText((1...7).map { "Scrolled-up notes, line \($0)" }.joined(separator: "\n"))
        try await Task.sleep(for: .seconds(1))
        still(held)
        let grown = box.frame.height - boxWas.height
        let said = "\"\(held.label)\" at \(was), now \(held.frame); the box \(boxWas), now \(box.frame)"
        XCTAssertGreaterThanOrEqual(grown, 3 * 20, "scrolled up: the box grew: \(said)")
        XCTAssertTrue(held.isHittable, "scrolled up: what is read still in sight: \(said)")
        XCTAssertLessThanOrEqual(abs(held.frame.minY - was.minY), grown + 1, "scrolled up: moved by no more than the box grew: \(said)")
        XCTAssertFalse(inSight(sent), "scrolled up: not taken to the end: \(said)")
        shot("composer-grown-scrolled-up")
    }

    /// A message that comes in rises into its place as it fades in, and ends where it stands
    /// when the conversation is opened anew, under the one before it and as far over the box
    /// as that one stood as the latest. One's own, sent, ends in sight over the box. A
    /// reaction's count that changes changes in place: the chip neither moves nor grows, nor
    /// does the message. As the web's and Android's tests of the same.
    func testAMessageThatComesInEndsInItsPlaceAndACountChangesInPlace() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "oda\(run)"
        try await lab.register(me, "oda-secret-1")
        let pim = try await lab.register("pim\(run)", "pim-secret-1", signedIn: true)
        let room = "Arrivals \(run)"
        let roomId = try await pim.createRoom(named: room, invite: ["@\(me):\(pim.server)"])
        try await pim.send("the clay is wedged", to: roomId)

        signIn(lab, me, "oda-secret-1")
        accept(room, saying: "the clay is wedged")
        let composer = element("composer")

        // Pim says something more, after Oda came in: the latest of the conversation.
        try await pim.send("the kiln is cooling", to: roomId)
        let before = message("the kiln is cooling")
        XCTAssertTrue(before.waitForExistence(timeout: 30), "what Pim said after Oda came")
        still(before)
        let gap = composer.frame.minY - before.frame.maxY

        // And more: once it has risen, it stands under the last, as far over the box as
        // that one stood; and where it stands when the conversation is opened anew.
        let wheel = try await pim.send("and the wheel is clean", to: roomId)
        let came = message("and the wheel is clean")
        XCTAssertTrue(came.waitForExistence(timeout: 30), "what Pim said next")
        still(came)
        let place = came.frame
        XCTAssertGreaterThanOrEqual(place.minY, before.frame.maxY - 0.1, "under the message before it")
        // (To within a pixel, a third of a point: the foot of a conversation that grew was
        // seen a pixel apart from where it stands opened anew, 676 against 675.67, on both
        // lab servers, as the layout rounds to the screen's pixels. A message that did not
        // end its rise would stand up to 8 points off. The distance has two edges, each to
        // within its pixel: 50 against 49.33, 26 December 2026.)
        XCTAssertEqual(composer.frame.minY - place.maxY, gap, accuracy: 0.7, "as far over the box as the latest stood")
        XCTAssertTrue(inSight(came), "in sight")
        back()
        XCTAssertTrue(came.waitForNonExistence(timeout: 10), "the list again")
        tap(app.buttons["room \(room)"], until: came, "the conversation again")
        still(came)
        let anew = came.frame
        XCTAssertEqual(anew.minY, place.minY, accuracy: 0.4, "where it stands in the conversation opened anew: \(place), \(anew)")
        XCTAssertEqual(anew.height, place.height, accuracy: 0.4, "as high as it stands there: \(place), \(anew)")

        // Pim reacts: the chip comes. Oda gives the same: its count goes up where it is.
        try await pim.react(to: wheel, with: "👍", in: roomId)
        let one = app.buttons.matching(NSPredicate(format: "identifier == 'reaction' AND label == '👍 1'")).firstMatch
        XCTAssertTrue(one.waitForExistence(timeout: 30), "Pim's reaction")
        still(one)
        still(came)
        let chip = one.frame
        let grounded = came.frame
        one.tap()
        let two = app.buttons.matching(NSPredicate(format: "identifier == 'reaction' AND label == '👍 2'")).firstMatch
        XCTAssertTrue(two.waitForExistence(timeout: 30), "Oda's too, counted")
        XCTAssertTrue(two.isSelected, "Oda's own among them")
        still(two)
        standsStill(two, at: chip, "the chip stands still as its count changes")
        standsStill(came, at: grounded, "the message stands still as the count changes")
        shot("arrived-and-counted")

        // Oda says something: it comes in, rises, and ends in sight over the box.
        say("the kiln can wait")
        let own = message("the kiln can wait")
        still(own)
        XCTAssertTrue(inSight(own), "one's own, in sight")
        XCTAssertLessThanOrEqual(own.frame.maxY, composer.frame.minY, "one's own, over the box")
        XCTAssertGreaterThanOrEqual(own.frame.minY, came.frame.maxY - 0.1, "one's own, under the rest")
    }

    /// What is drawn smaller than a finger is touched around its drawing too, 44 points of it
    /// (the design inventory's 6.1, "Touch"), without anything moving: a reaction's chip a
    /// little under it, the row of who has read up to a message a little under that, and the
    /// search's cross beside it. Each touch is past the drawing, whether XCTest reads the
    /// element's frame as what is drawn or as where it is touched. As Android's `TouchTest`.
    func testSmallThingsAreTouchedAroundTheirDrawing() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "ivo\(run)"
        try await lab.register(me, "ivo-secret-1")
        let pia = try await lab.register("pia\(run)", "pia-secret-1", signedIn: true)
        let room = "Touches \(run)"
        let roomId = try await pia.createRoom(named: room, invite: ["@\(me):\(pia.server)"])
        try await pia.send("the kiln is warm", to: roomId)
        let glaze = try await pia.send("and the glaze is mixed", to: roomId)
        try await pia.react(to: glaze, with: "👍", in: roomId)

        signIn(lab, me, "ivo-secret-1")
        accept(room, saying: "and the glaze is mixed")
        // Ivo answers, which Pia has not read: who has read up to where stays under Pia's
        // last, over Ivo's answer and the room above it.
        say("good, I am on my way")
        let said = message("and the glaze is mixed")
        still(said)
        let place = said.frame

        // Under the chip, past its drawing: Ivo's own is given as well.
        let one = app.buttons.matching(NSPredicate(format: "identifier == 'reaction' AND label == '👍 1'")).firstMatch
        XCTAssertTrue(one.waitForExistence(timeout: 30), "Pia's reaction")
        still(one)
        under(one, by: 20).tap()
        let two = app.buttons.matching(NSPredicate(format: "identifier == 'reaction' AND label == '👍 2'")).firstMatch
        XCTAssertTrue(two.waitForExistence(timeout: 30), "Ivo's too, from a touch under the chip")
        XCTAssertTrue(two.isSelected, "Ivo's own among them")

        // Under the row of who has read it, past its drawing: the list of them.
        let readers = app.buttons.matching(NSPredicate(format: "identifier == 'readers' AND label CONTAINS %@", "pia\(run)")).firstMatch
        XCTAssertTrue(readers.waitForExistence(timeout: 30), "who has read up to where")
        still(readers)
        XCTAssertGreaterThan(readers.frame.midY, place.midY, "under Pia's last message")
        under(readers, by: 16).tap()
        XCTAssertTrue(app.buttons["reader"].waitForExistence(timeout: 15), "the list of who has read it, from a touch under its row")
        app.buttons["readers-close"].tap()
        XCTAssertTrue(app.buttons["reader"].waitForNonExistence(timeout: 15), "the conversation again")
        standsStill(said, at: place, "nothing moved for any of it", within: onePixel + 0.1)

        // Beside the search's cross, past its drawing: the box is emptied.
        tap(app.buttons["room-search"], until: element("search"), "the search of this conversation")
        let box = element("search")
        box.tap()
        box.typeText("glaze")
        let clear = app.buttons["search-clear"]
        XCTAssertTrue(clear.waitForExistence(timeout: 15), "the cross that empties the box")
        clear.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5)).withOffset(CGVector(dx: 15, dy: 0)).tap()
        XCTAssertTrue(clear.waitForNonExistence(timeout: 15), "the box emptied, from a touch beside its cross")
        shot("touched-around")
    }

    /// The point `by` points under the middle of `element`.
    private func under(_ element: XCUIElement, by: CGFloat) -> XCUICoordinate {
        element.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5)).withOffset(CGVector(dx: 0, dy: by))
    }

    /// With ordinary text the way up floats clear of the messages even after
    /// she scrolls. The day appears below the button and leaves the messages
    /// where she stopped once it fades.
    func testScrollingRevealsMessagesBeneathTheUnreadButtonAndDay() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "ila\(run)"
        let ila = try await lab.register(me, "ila-secret-1", signedIn: true)
        let ben = try await lab.register("ben\(run)", "ben-secret-1", signedIn: true)
        let room = "Shelves \(run)"
        let roomId = try await ben.createRoom(named: room, invite: [ila.userId])
        try await ila.join(roomId)
        let pinned = try await ben.send("The list", to: roomId)
        try await ben.setState("m.room.pinned_events", ["pinned": [pinned]], in: roomId)
        let read = try await ben.send("The shelves", to: roomId)
        signIn(lab, me, "ila-secret-1")
        let row = app.buttons["room \(room)"]
        let pin = app.buttons["pinned-open"]
        tap(row, until: message("The shelves"), "the conversation")
        try await eventually("the pin in sight") { inSight(pin) }
        back()
        try await eventually("where Ila left, at the server") { await ila.leftAt(in: roomId) == read }
        try await eventually("caught up in Ila's room list") {
            guard row.exists else { return false }
            let label = row.label
            return label.contains("The shelves") && !label.contains(" unread")
        }

        // Wait for the whole batch before opening. Seeing the line in a partly
        // caught-up conversation would take the button away.
        for n in 1...48 { try await ben.send("shelf \(n) is ready now", to: roomId) }
        try await eventually("all the shelves in the room list", seconds: 60) {
            guard row.exists else { return false }
            let label = row.label
            return label.contains("shelf 48 is ready now") && label.contains("48 unread")
        }
        let last = message("shelf 48 is ready now")
        let jump = app.buttons["jump-unread"]
        let day = element("day-chip")
        let view = app.scrollViews.containing(.any, identifier: "message").firstMatch
        let composer = element("composer")
        tap(row, until: last, "at the latest message")
        try await eventually("the pin, way up and latest message in sight") {
            inSight(pin) && inSight(jump) && jump.isEnabled && inSight(last) && view.exists && composer.exists
        }
        still(last)
        let window = app.windows.firstMatch.frame

        // Find the first whole row below each bar by its words. Take one look
        // at the messages and both chips together while the day is still there.
        struct Look {
            var up = CGRect.null, day = CGRect.null
            var rows: [String: CGRect] = [:]

            func first(below bar: CGRect, in view: CGRect) throws -> (String, CGRect) {
                let whole = rows.filter { $0.value.minY >= bar.maxY && view.contains($0.value) }
                let first = try XCTUnwrap(whole.min { $0.value.minY < $1.value.minY })
                return (first.key, first.value)
            }
        }
        func look() throws -> Look {
            var seen = Look()
            func visit(_ item: any XCUIElementSnapshot) {
                if item.identifier == "jump-unread" { seen.up = item.frame }
                if item.identifier == "day-chip" { seen.day = item.frame }
                if item.identifier == "message", !item.frame.isEmpty, window.contains(item.frame),
                   let found = item.label.range(of: #"shelf \d+ is ready now"#, options: .regularExpression) {
                    seen.rows[String(item.label[found])] = item.frame
                }
                item.children.forEach(visit)
            }
            visit(try app.snapshot())
            return seen
        }

        // A whole row below the button can look fine while the button covers
        // the one just above. Check the scroll view itself, allowing for the
        // chip's 44 pt touch area beyond its VoiceOver frame (Tokens.swift).
        func clear(_ button: CGRect, of messages: CGRect) {
            XCTAssertLessThan(button.width, messages.width, "a chip at ordinary sizes")
            XCTAssertEqual(button.midX, messages.midX, accuracy: 1, "the way up in the middle")
            let extra = max(0, 44 - button.height) / 2
            XCTAssertLessThanOrEqual(button.maxY + extra, messages.minY, "the way up clear of every message")
        }

        let start = try look()
        let viewport = view.frame
        let (top, before) = try start.first(below: pin.frame, in: viewport)
        XCTAssertTrue(start.day.isNull, "no day over the latest message")
        XCTAssertFalse(start.up.isEmpty)
        XCTAssertTrue(window.contains(start.up) && start.up.minY >= pin.frame.maxY)
        note("floating-start \(top) \(before), jump \(start.up), pin \(pin.frame), overlap \(before.intersects(start.up))")
        shot("floating-start")
        clear(start.up, of: viewport)
        XCTAssertFalse(before.intersects(start.up))
        XCTAssertTrue(inSight(message(top)), "the first whole message within reach")

        // As in testGoingBackShowsTheDay, another short drag if the look was late.
        var stop = Look()
        for _ in 0..<3 where stop.day.isNull {
            goBack(by: 0.15, times: 1)
            stop = try look()
        }
        shot("floating-day")
        XCTAssertFalse(stop.up.isEmpty || stop.day.isEmpty, "the way up and the day together")
        XCTAssertTrue(window.contains(stop.up) && window.contains(stop.day))
        XCTAssertGreaterThanOrEqual(stop.up.minY, pin.frame.maxY)
        XCTAssertGreaterThanOrEqual(stop.day.minY, stop.up.maxY, "the day below the way up")
        standsStill(view, at: viewport, "no room taken by the day")
        clear(stop.up, of: viewport)
        let (next, underDay) = try stop.first(below: stop.up, in: viewport)
        let moved = try XCTUnwrap(stop.rows[top])
        XCTAssertGreaterThan(moved.minY, before.minY, "the message moved with her hand")
        XCTAssertLessThan(underDay.midY, moved.midY, "an older message below the button")
        note("floating-day \(top) \(moved), \(next) \(underDay), jump \(stop.up), day \(stop.day), overlap \(underDay.intersects(stop.day))")

        XCTAssertTrue(day.waitForNonExistence(timeout: 15), "the day gone again")
        XCTAssertTrue(inSight(pin) && inSight(jump) && jump.isEnabled, "both buttons still within reach")
        standsStill(jump, at: stop.up, "the way up stays in place")
        standsStill(view, at: viewport, "the messages keep their room when the day fades")
        let visible = view.frame.intersection(window)
        clear(jump.frame, of: visible)
        for (text, frame) in [(top, moved), (next, underDay)] {
            let item = message(text)
            XCTAssertTrue(inSight(item), "\(text) within reach")
            standsStill(item, at: frame, "\(text) stayed where she stopped")
            let now = item.frame, up = jump.frame, box = composer.frame
            XCTAssertTrue(visible.contains(now), "\(text) whole in the conversation")
            XCTAssertGreaterThanOrEqual(now.minY, up.maxY, "\(text) clear of the way up")
            XCTAssertLessThan(now.maxY, box.minY, "\(text) above the box")
            note("floating-clear \(text) \(now), jump \(up), view \(visible), box \(box)")
        }
        XCTAssertFalse(day.exists, "the day stays gone")
        shot("floating-clear")
    }

    /// Even at the picker's highest stop a strip of the messages stays in sight, below a pin
    /// and the way up to what is new, which take room under the bar too (they took all of the
    /// 48 points left before the stops were measured from under them), and the latest message
    /// stays whole in that strip as the picker is dragged up from where it opens (it was left
    /// under the box). Put away, the latest is back where it was.
    func testTheTallestPickerLeavesRoomBelowThePinAndTheUnreadButton() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "lia\(run)"
        let lia = try await lab.register(me, "lia-secret-1", signedIn: true)
        let tom = try await lab.register("tom\(run)", "tom-secret-1", signedIn: true)
        let room = "Tiles \(run)"
        let roomId = try await tom.createRoom(named: room, invite: [lia.userId])
        try await lia.join(roomId)
        let pinned = try await tom.send("The colours", to: roomId)
        try await tom.setState("m.room.pinned_events", ["pinned": [pinned]], in: roomId)
        let read = try await tom.send("The first tiles", to: roomId)
        signIn(lab, me, "lia-secret-1")
        let row = app.buttons["room \(room)"]
        let pin = app.buttons["pinned-open"]
        tap(row, until: message("The first tiles"), "the conversation")
        try await eventually("the pin in sight") { inSight(pin) }
        back()
        try await eventually("where Lia left, at the server") { await lia.leftAt(in: roomId) == read }
        try await eventually("caught up in Lia's room list") {
            guard row.exists else { return false }
            let label = row.label
            return label.contains("The first tiles") && !label.contains(" unread")
        }
        for n in 1...32 { try await tom.send("Tile \(n) is blue", to: roomId) }
        try await eventually("all the tiles before opening", seconds: 60) {
            guard row.exists else { return false }
            let label = row.label
            return label.contains("Tile 32 is blue") && label.contains("32 unread")
        }

        let last = message("Tile 32 is blue")
        let jump = app.buttons["jump-unread"]
        let messages = app.scrollViews.containing(.any, identifier: "message").firstMatch
        let box = element("composer"), emoji = element("emoji-button")
        let picker = element("picker"), handle = element("picker-handle")
        let window = app.windows.firstMatch.frame
        tap(row, until: last, "at the latest message")
        try await eventually("the pin, way up, latest message and picker button") {
            inSight(pin) && inSight(jump) && jump.isEnabled && inSight(last) && inSight(emoji)
        }
        still(last)
        let place = last.frame, boxPlace = box.frame

        // The picker's frame may include the bottom safe area or leave it out.
        // Track the top, like PickerTests. Never wait for the disputed strip.
        func atRest(open: Bool) async throws -> Bool {
            var previous: [CGFloat] = []
            let until = Date().addingTimeInterval(15)
            while Date() < until {
                if box.exists, picker.exists == open, handle.exists == open {
                    var positions = [box.frame.minY]
                    if open { positions += [picker.frame.minY, handle.frame.midY] }
                    for item in [pin, jump, messages, last] {
                        let bounds = item.exists ? item.frame : .zero
                        positions += [bounds.minY, bounds.maxY]
                    }
                    if positions.elementsEqual(previous, by: { abs($0 - $1) < 0.5 }) { return true }
                    previous = positions
                } else {
                    previous = []
                }
                try await Task.sleep(for: .milliseconds(300))
            }
            return false
        }

        // Save the bounds even if a control or the scroll view disappeared.
        // The scroll view can extend behind the box. Its outer padding takes
        // 8 pt above the field. The way up is touched over at least 44 pt.
        func check(_ phase: String, settled: Bool, open: Bool, raisedFrom: CGFloat? = nil) -> CGFloat {
            func frame(_ item: XCUIElement) -> CGRect { item.exists ? item.frame : .null }
            let nav = frame(app.navigationBars.firstMatch), bar = frame(pin), up = frame(jump)
            let view = frame(messages), field = frame(box), end = frame(last)
            let panel = frame(picker), grip = frame(handle)
            let bounds = [("window", window), ("nav", nav), ("pin", bar), ("jump", up), ("messages", view),
                          ("box", field), ("last", end), ("picker", panel), ("handle", grip)]
            let edge = up.maxY + max(0, 44 - up.height) / 2
            let above = max(nav.maxY, bar.maxY, edge), below = min(window.maxY, field.minY - 8)
            let top = max(above, view.minY), bottom = min(below, view.maxY)
            let present = [nav, bar, up, field].allSatisfy { !$0.isEmpty }
            let gap = present ? "\(below - above)" : "unknown"
            let strip = present && !view.isEmpty ? "\(bottom - top)" : "unknown"
            let report = bounds.map { name, rect in name + "=" + (rect.isNull ? "none" : "\(rect)") }
            let buttons = inSight(pin) && inSight(jump) && jump.isEnabled && inSight(emoji)
            let keyboard = app.keyboards.firstMatch.exists
            note("jump-picker-\(phase) " + report.joined(separator: " ")
                 + " gap=\(gap) strip=\(strip) buttons=\(buttons) keyboard=\(keyboard) settled=\(settled)")
            XCTAssertTrue(settled && !keyboard, "the box and picker at rest without a keyboard")
            if open {
                XCTAssertFalse(panel.isEmpty || grip.isEmpty)
                XCTAssertTrue(inSight(handle) && window.contains(grip))
                XCTAssertLessThanOrEqual(field.maxY, panel.minY + 1, "the box over the picker")
                if let raisedFrom {
                    // (Some 84 points on an iPhone 18 Pro, under a pinned bar of 44 points: high
                    // leaves the strip of messages under the pin and the way up, wherever they end.)
                    XCTAssertGreaterThan(raisedFrom - panel.minY, window.height * 0.08, "dragged from open to high")
                } else {
                    XCTAssertGreaterThanOrEqual(window.maxY - panel.minY, window.height * 0.45 - 2)
                }
            } else {
                XCTAssertTrue(panel.isNull && grip.isNull)
            }
            XCTAssertTrue(present && buttons && !view.isEmpty, "messages and both ways up still in reach")
            XCTAssertTrue(window.contains(bar) && window.contains(up) && window.contains(field))
            XCTAssertGreaterThanOrEqual(bar.minY, nav.maxY)
            XCTAssertGreaterThanOrEqual(up.minY, bar.maxY)
            XCTAssertGreaterThanOrEqual(view.minY, edge)
            XCTAssertGreaterThanOrEqual(bottom - top, 30, "a strip for messages below both buttons")
            XCTAssertTrue(inSight(last) && view.contains(end) && end.minY >= top && end.maxY <= bottom,
                          "the last tile in view")
            return panel.minY
        }

        emoji.tap()
        let opened = try await atRest(open: true)
        shot("jump-picker-open")
        let start = check("open", settled: opened, open: true)
        // Of the three stops only high is above the opening one.
        let from = handle.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5))
        from.press(forDuration: 0.1, thenDragTo: from.withOffset(CGVector(dx: 0, dy: -0.3 * window.height)),
                   withVelocity: .slow, thenHoldForDuration: 0.4)
        let high = try await atRest(open: true)
        shot("jump-picker-high")
        _ = check("high", settled: high, open: true, raisedFrom: start)
        emoji.tap()
        let closed = try await atRest(open: false)
        shot("jump-picker-closed")
        _ = check("closed", settled: closed, open: false)
        // Back at the end above the box, where it was to within a point and a half. With the box
        // back where it was to the pixel, the latest came back a third, two thirds or a whole
        // point lower than before the picker opened (one to three of the screen's pixels; on
        // both servers, in five runs of 18 December 2026, with the picker kept at the end or
        // not; why, not found). No one sees that as a move; the 95 points it was once left
        // under the box are.
        let back = last.frame, boxBack = box.frame
        note("jump-picker-back last \(place) -> \(back), box \(boxPlace) -> \(boxBack)")
        standsStill(box, at: boxPlace, "the box back where it was", within: onePixel + 0.01)
        standsStill(last, at: place, "the latest back where it was before opening the picker", within: 1.5)
    }
}
