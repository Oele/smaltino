import XCTest

/// Notifications: offered in a notice above the rooms, and the homeserver told how to wake
/// this device through the gateway once the user asks; a token Apple replaces; off and on
/// again in the settings, and in iOS's own; a notification touched opens its room; gone at
/// signing out. While the app is on screen, one for another room than the conversation on
/// screen is shown over it, as in Element X; one for that conversation is not.
///
/// Apple is stood in for, since a test is not to depend on it: the app is started with the
/// token Apple would give (`--push-token`) and with a gateway's address (`--push-gateway`:
/// a build for the simulator has none, and offers nothing), and announces a room itself
/// when it leaves the screen (`--announce`), as a notification from Apple would; or, on
/// screen, says each message as one from Apple would come (`--announce-arrivals`).
final class PushTests: AppTest {
    private let gateway = "https://push.invalid/_matrix/push/v1/notify"
    private let springboard = XCUIApplication(bundleIdentifier: "com.apple.springboard")
    /// What the app's extension for notifications writes under the title of a notification
    /// that it lets pass as it came, in a build for testing, followed by why.
    private let mark = "seen on its way"

    /// The keys of the pushers the homeserver has for `someone`.
    private func woken(_ someone: Someone) async throws -> [String] {
        try await someone.pushers().compactMap { $0["pushkey"] as? String }.sorted()
    }

    /// iOS asks whether the app may notify, the first time on a simulator: it may.
    private func allowNotifications() {
        let allow = springboard.buttons["Allow"]
        if allow.waitForExistence(timeout: 10) { allow.tap() }
    }

    /// Touches a button of the notice until the notice has gone: right after iOS's offer to
    /// keep the password a touch can be lost.
    private func answer(_ button: XCUIElement, allowing: Bool = false) {
        for _ in 0..<3 where button.exists {
            notNowToSavingThePassword(seconds: 0)
            button.tap()
            if allowing { allowNotifications() }
            if button.waitForNonExistence(timeout: 5) { return }
        }
    }

    /// Switches notifications in the settings, and comes back to
    /// the rooms.
    private func switchNotifications() {
        openSettings("notifications")
        flip("notify")
        closeAccount()
    }

    func testNotificationsAskedForReplacedSwitchedAndGoneAtSigningOut() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "sal\(run)"
        // Sal through the API as well: to see what the homeserver knows, and for a room.
        let sal = try await lab.register(me, "sal-secret-1", signedIn: true)
        let room = "Kiln \(run)"
        let roomId = try await sal.createRoom(named: room, invite: [])
        try await sal.send("Fired at cone six.", to: roomId)
        let first = String(repeating: "a1", count: 32)
        let second = String(repeating: "b2", count: 32)

        app.launchArguments += ["--push-gateway", gateway, "--push-token", first]
        signIn(lab, me, "sal-secret-1")

        // Offered above the rooms. Nothing is asked of iOS, or told to the homeserver,
        // before the user says so.
        let turnOn = app.buttons["notice Turn on"]
        XCTAssertTrue(turnOn.waitForExistence(timeout: 60), "the notice that offers notifications")
        let asked = app.descendants(matching: .any)
            .matching(NSPredicate(format: "label CONTAINS %@", "Hear of new messages while Smaltino is in the background?")).firstMatch
        XCTAssertTrue(asked.exists, "the notice's words, with the app's name as it is written")
        shot("notifications-offered")
        let before = try await woken(sal)
        XCTAssertEqual(before, [], "no pusher before the user asks")
        answer(turnOn, allowing: true)
        XCTAssertTrue(turnOn.waitForNonExistence(timeout: 30), "the notice, once answered")
        try await eventually("the homeserver knows how to wake this device") { try await self.woken(sal) == [first] }
        let pusher = try await sal.pushers()[0]
        let data = pusher["data"] as? [String: Any]
        XCTAssertEqual(pusher["app_id"] as? String, "net.oele.smaltino.ios.dev", "a build for the simulator is of Apple's sandbox")
        XCTAssertEqual(pusher["app_display_name"] as? String, "Smaltino", "what other apps list the pusher as")
        XCTAssertEqual(data?["url"] as? String, gateway)
        XCTAssertEqual(data?["format"] as? String, "event_id_only", "nothing of what is said goes to the gateway")

        // Started again with another token, as Apple gives now and then: the homeserver
        // knows that one, and no longer the one before.
        app.terminate()
        app.launchArguments = ["--push-gateway", gateway, "--push-token", second, "--announce", roomId]
        app.launch()
        let row = app.buttons["room \(room)"]
        XCTAssertTrue(row.waitForExistence(timeout: 60), "the room, after a restart")
        XCTAssertFalse(turnOn.exists, "not offered again")
        try await eventually("the new token in place of the old") { try await self.woken(sal) == [second] }

        // A notification of a room, touched while the app is out of sight, opens that room.
        XCUIDevice.shared.press(.home)
        let announced = springboard.descendants(matching: .any)
            .matching(NSPredicate(format: "label CONTAINS[c] %@", "New message")).firstMatch
        XCTAssertTrue(announced.waitForExistence(timeout: 30), "the notification")
        shot("notification")
        announced.tap()
        XCTAssertTrue(message("Fired at cone six.").waitForExistence(timeout: 30), "the room the notification was about")
        app.navigationBars.buttons.firstMatch.tap()

        // Off in the settings: the homeserver forgets how to wake this device. And
        // after a new start it is not offered again: no was said.
        switchNotifications()
        try await eventually("no pusher once switched off") { try await self.woken(sal).isEmpty }
        app.terminate()
        app.launchArguments = ["--push-gateway", gateway, "--push-token", second]
        app.launch()
        XCTAssertTrue(row.waitForExistence(timeout: 60), "the room, after another restart")
        XCTAssertFalse(turnOn.waitForExistence(timeout: 3), "not offered to whoever said no")
        let off = try await woken(sal)
        XCTAssertEqual(off, [], "still off after a restart")

        // On again there; and signing out takes it away.
        switchNotifications()
        try await eventually("the pusher again, switched on") { try await self.woken(sal) == [second] }
        openSettings()
        signOutHere()
        XCTAssertTrue(app.textFields["server"].waitForExistence(timeout: 30), "the sign-in form after signing out")
        try await eventually("no pusher after signing out") { try await self.woken(sal).isEmpty }
    }

    /// Signs in as `name` with notifications on, through the gateway at `real` that has
    /// Apple's key, and waits until the homeserver has the token Apple gave this simulator.
    private func signInToBeWoken(_ lab: Lab, _ name: String, _ password: String, _ someone: Someone, through real: String) async throws {
        app.launchArguments += ["--push-gateway", real]
        signIn(lab, name, password)
        let turnOn = app.buttons["notice Turn on"]
        XCTAssertTrue(turnOn.waitForExistence(timeout: 60), "the notice that offers notifications")
        answer(turnOn, allowing: true)
        // A token of Apple's own: 32 bytes or more, in hexadecimal.
        try await eventually("Apple's token at the homeserver", seconds: 60) {
            try await self.woken(someone).contains { $0.count >= 64 && $0.allSatisfy(\.isHexDigit) }
        }
    }

    /// Sends the app off the screen, and gives it the moment its pause takes: what comes
    /// now is announced by iOS, and worded by the app's extension, without the app.
    private func leaveTheScreen() async throws {
        XCUIDevice.shared.press(.home)
        let away = app.wait(for: .runningBackground, timeout: 30) || app.state == .runningBackgroundSuspended
        XCTAssertTrue(away, "the app, off the screen")
        try await Task.sleep(for: .seconds(3))
    }

    /// Something of a notification on the simulator's screen, outside the app, that says `words`.
    private func notification(_ words: String) -> XCUIElement {
        springboard.descendants(matching: .any)
            .matching(NSPredicate(format: "label CONTAINS[c] %@", words)).firstMatch
    }

    /// Waits for the notification that says `what`, and sees that it says `who` wrote it,
    /// and where (`room`) for a room that is not a conversation of two: iOS shows them on
    /// two lines in place of the title (as for an app that people talk in: the extension's
    /// NotificationFaces.swift). A picture of it is kept as `picture`. Gives what to touch
    /// to open it.
    private func announced(_ what: String, by who: String, in room: String? = nil, _ picture: String) -> XCUIElement {
        let said = notification(what)
        XCTAssertTrue(said.waitForExistence(timeout: 90), "the notification that says \"\(what)\", through Apple")
        XCTAssertTrue(said.label.contains(who), "who wrote it, on the notification: \(who), in \(said.label)")
        if let room { XCTAssertTrue(said.label.contains(room), "where, on the notification: \(room), in \(said.label)") }
        // (It is there for the test before it has slid into view: the picture a moment later.)
        Thread.sleep(forTimeInterval: 0.7)
        shot(picture)
        return said
    }

    /// The whole way, with Apple in it: the token Apple gives the simulator, the lab
    /// homeserver knocking at a gateway that has Apple's key, Apple's sandbox, the app's
    /// extension reading the message (SmaltinoNotifications: iOS starts it only for a
    /// notification that came through Apple), and the notification on the simulator's
    /// screen saying who wrote and what, touched. Only when asked for, since it depends on
    /// Apple: scripts/ios.sh test with SMALTINO_IOS_APPLE set to the address of such a
    /// gateway, where the lab homeserver reaches it.
    func testARealNotificationComesThroughApple() async throws {
        guard let real = ProcessInfo.processInfo.environment["SMALTINO_APPLE"], !real.isEmpty else {
            throw XCTSkip("with Apple in it only when asked for: SMALTINO_IOS_APPLE")
        }
        let lab = try Lab()
        let run = Lab.run
        let me = "vic\(run)"
        let vic = try await lab.register(me, "vic-secret-1", signedIn: true)
        let wim = try await lab.register("wim\(run)", "wim-secret-1", signedIn: true)
        let room = "Glaze \(run)"
        let roomId = try await wim.createRoom(named: room, invite: [vic.userId])
        try await vic.join(roomId)
        try await signInToBeWoken(lab, me, "vic-secret-1", vic, through: real)

        // With the app off the screen, a message is announced by who wrote it, where, and
        // what it says: the push said none of that.
        try await leaveTheScreen()
        try await wim.send("Celadon, three coats.", to: roomId)
        _ = announced("Celadon, three coats.", by: "wim\(run)", in: room, "notification-through-apple")

        // What the user wrote themselves, on another device, wakes nobody: the homeserver
        // sends no push for it. (Had it sent one, the extension would have let it pass as
        // it came, marked as below.)
        try await vic.send("Mine, from elsewhere.", to: roomId)
        XCTAssertFalse(notification(mark).waitForExistence(timeout: 10), "a notification of one's own message")

        // A message that was deleted before the device could ask for it has nothing to
        // say. The extension shows nothing at all for it, with Apple's leave to
        // (NotificationFilter.swift). A build without that leave (SMALTINO_IOS_NSE_FILTERING=0)
        // cannot take a notification away: it goes on as it came, with the words of the push,
        // and a build for testing says under the title why.
        let deleted = try await wim.send("Never mind this one.", to: roomId)
        try await wim.deleteBeforeItIsAnnounced(deleted, in: roomId)
        if Build.notificationFiltering {
            XCTAssertFalse(notification(mark).waitForExistence(timeout: 30), "the notification of a deleted message, as it came")
            XCTAssertFalse(notification("New message").exists, "the words the push came with")
        } else {
            XCTAssertTrue(notification("\(mark): nothing to announce").waitForExistence(timeout: 90),
                          "the notification of a deleted message, as it came")
            shot("notification-as-it-came")
            XCTAssertTrue(notification("New message").exists, "the words the push came with")
        }
        XCTAssertFalse(notification("Never mind this one.").exists, "the words of a deleted message")

        // And touched, a notification opens its room.
        try await wim.send("Second firing on Friday.", to: roomId)
        let last = announced("Second firing on Friday.", by: "wim\(run)", in: room, "notification-touched")
        last.tap()
        XCTAssertTrue(message("Second firing on Friday.").waitForExistence(timeout: 30), "the room the notification was about")

        // A notification speaks the language chosen in the app, which the app keeps where
        // its extension reads it too: Dutch, chosen now, for an invitation. (The extension's
        // process may well be the one that worded the notifications above, in English.)
        app.navigationBars.buttons.firstMatch.tap()
        openSettings("language")
        reach(element("language-nl"), "the languages")
        element("language-nl").tap()
        XCTAssertTrue(app.navigationBars["Taal"].waitForExistence(timeout: 10), "the settings, in Dutch")
        closeAccount()
        try await leaveTheScreen()
        let invitedTo = "Raku day \(run)"
        _ = try await wim.createRoom(named: invitedTo, invite: [vic.userId])
        _ = announced("wim\(run) heeft je uitgenodigd", by: "wim\(run)", in: invitedTo, "notification-invitation-in-dutch")
    }

    /// The same way for a message only this device can read: the extension reads it with
    /// the device's keys, from the stores it shares with the app. The first message's key
    /// is not on the device yet (it waits at the homeserver for an app that is not
    /// listening), so the extension fetches it; the app, back on screen, reads what the
    /// extension read, and goes on reading while the extension is started beside it for a
    /// message in the room it has open, of which nothing is announced. Only when asked
    /// for, as the test above.
    func testARealNotificationOfAnEncryptedMessageIsReadOnTheDevice() async throws {
        guard let real = ProcessInfo.processInfo.environment["SMALTINO_APPLE"], !real.isEmpty else {
            throw XCTSkip("with Apple in it only when asked for: SMALTINO_IOS_APPLE")
        }
        let lab = try Lab()
        let run = Lab.run
        let me = "vic\(run)"
        let vic = try await lab.register(me, "vic-secret-1", signedIn: true)
        try await lab.register("pim\(run)", "pim-secret-1")
        let pim = try await Peer.signIn(lab, "pim\(run)", "pim-secret-1")
        let room = "Kiln log \(run)"
        let who = "pim\(run)"
        try await signInToBeWoken(lab, me, "vic-secret-1", vic, through: real)

        // An encrypted room, joined in the app; Vic writes first, so that Pim's device
        // knows hers before it has anything to say.
        let roomId = try await pim.client.createRoom(name: room, invite: [vic.userId], encrypted: true, space: nil)
        expandSection("Invites")
        let accept = app.buttons["accept \(room)"]
        XCTAssertTrue(accept.waitForExistence(timeout: 60), "the invitation to \(room)")
        tap(accept, until: element("composer"), "the conversation")
        let composer = element("composer")
        composer.tap()
        composer.typeText("Vic is here")
        app.buttons["send"].tap()
        XCTAssertTrue(message("Vic is here").waitForExistence(timeout: 30), "her own message")
        let timeline = try await pim.client.openTimeline(roomId: roomId, listener: PushUnheard())

        // Off the screen. Pim's first message: its key was sent to this device and waits
        // at the homeserver, so the extension fetches it. The second: the key is in the
        // store now, put there by the extension.
        try await leaveTheScreen()
        try await timeline.sendText(text: "Cone 6, held twenty minutes")
        _ = announced("Cone 6, held twenty minutes", by: who, in: room, "notification-encrypted")
        try await timeline.sendText(text: "Bisque at nine tomorrow")
        _ = announced("Bisque at nine tomorrow", by: who, in: room, "notification-encrypted-again")

        // Back on screen, in the conversation that was open: the app reads both, with the
        // keys the extension fetched. Its sync for keys goes on from where the extension's
        // left the connection (vendor/README.md); before, it was refused there and started
        // over, the room list with it, which left the open conversation with the newest
        // messages only. Either way the conversation is whole, back to where the room begins.
        app.activate()
        XCTAssertTrue(message("Bisque at nine tomorrow").waitForExistence(timeout: 60), "the second message, read by the app")
        shot("back-at-once")
        XCTAssertTrue(message("Cone 6, held twenty minutes").waitForExistence(timeout: 60), "the first message, read by the app")
        XCTAssertTrue(message("Vic is here").waitForExistence(timeout: 30), "what was there before the app left")
        XCTAssertTrue(showing("This is the beginning of the conversation.").waitForExistence(timeout: 30),
                      "the conversation, whole again back to its start")
        shot("back-after-notifications")

        // On screen with the room open, the app shows what comes itself and nothing is
        // announced over it. iOS starts the extension for it all the same, beside the
        // app and on the same stores; the app goes on reading after.
        try await timeline.sendText(text: "Glaze fired clean")
        XCTAssertTrue(message("Glaze fired clean").waitForExistence(timeout: 60), "a message while the room is open")
        XCTAssertFalse(notification("Glaze fired clean").waitForExistence(timeout: 10), "a notification over the open room")
        XCTAssertFalse(notification(mark).exists, "a notification over the open room, as it came")
        try await timeline.sendText(text: "Unloading at noon")
        XCTAssertTrue(message("Unloading at noon").waitForExistence(timeout: 60), "what follows, read by the app")

        // And off the screen once more: announced with its words, and touched, it opens
        // the room.
        try await leaveTheScreen()
        try await timeline.sendText(text: "Bring the tongs")
        let last = announced("Bring the tongs", by: who, in: room, "notification-encrypted-touched")
        last.tap()
        XCTAssertTrue(message("Bring the tongs").waitForExistence(timeout: 30), "the room the notification was about")
    }

    /// On screen, as in Element X: a message in another room than the conversation on screen
    /// is shown over the app, as a banner that leads there when touched, and is kept with the
    /// other notifications; one in the conversation on screen is not, it shows there. iOS asks
    /// the app about each (`willPresent`), as it does for one that came through Apple: here
    /// the app says what the core announces as a notification from Apple would come, worded
    /// as the extension words it (`--announce-arrivals`), since the extension runs only for
    /// what comes through Apple.
    func testOnScreenAnotherRoomIsShownOverTheAppNotTheConversationOnScreen() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "tea\(run)"
        let tea = try await lab.register(me, "tea-secret-1", signedIn: true)
        let ugo = try await lab.register("ugo\(run)", "ugo-secret-1", signedIn: true)
        // Two rooms of Ugo's that Tea is in before the app signs in: nothing of them is news.
        let kiln = "Kiln \(run)"
        let glaze = "Glaze \(run)"
        let kilnId = try await ugo.createRoom(named: kiln, invite: [tea.userId])
        let glazeId = try await ugo.createRoom(named: glaze, invite: [tea.userId])
        try await tea.join(kilnId)
        try await tea.join(glazeId)

        app.launchArguments += ["--push-gateway", gateway, "--push-token", String(repeating: "e5", count: 32),
                                "--announce-arrivals", "--tell-notifications"]
        signIn(lab, me, "tea-secret-1")
        let turnOn = app.buttons["notice Turn on"]
        XCTAssertTrue(turnOn.waitForExistence(timeout: 60), "the notice that offers notifications")
        answer(turnOn, allowing: true)
        XCTAssertTrue(turnOn.waitForNonExistence(timeout: 30), "the notice, once answered")
        let kilnRow = app.buttons["room \(kiln)"]
        XCTAssertTrue(kilnRow.waitForExistence(timeout: 60), "the Kiln, in the list")
        XCTAssertTrue(app.buttons["room \(glaze)"].waitForExistence(timeout: 60), "the Glaze, in the list")

        // The Kiln on screen: what Ugo writes there shows, and nothing over it. What he writes
        // in the Glaze comes over it: who and where, and what.
        tap(kilnRow, until: element("composer"), "the Kiln's conversation")
        try await ugo.send("The kiln is hot.", to: kilnId)
        XCTAssertTrue(message("The kiln is hot.").waitForExistence(timeout: 30), "the Kiln's message, on screen")
        try await ugo.send("The glaze is mixed.", to: glazeId)
        let banner = notification("The glaze is mixed.")
        XCTAssertTrue(banner.waitForExistence(timeout: 30), "the Glaze's message, over the Kiln")
        XCTAssertTrue(banner.label.contains(glaze), "where, on the banner: \(banner.label)")
        Thread.sleep(forTimeInterval: 0.7)
        shot("notification-over-the-app")
        XCTAssertFalse(notification("The kiln is hot.").exists, "the Kiln's message, over the Kiln")
        // As iOS keeps them: the Glaze's, not the Kiln's.
        let told = element("notifications-told")
        try await eventually("the Glaze's message among the notifications", seconds: 15) {
            told.exists && told.label.contains("The glaze is mixed.")
        }
        XCTAssertFalse(told.label.contains("The kiln is hot."), "the Kiln's message among the notifications: \(told.label)")

        // Touched, it leads to the Glaze, and is done with.
        banner.tap()
        XCTAssertTrue(message("The glaze is mixed.").waitForExistence(timeout: 30), "the Glaze, from the banner")
        try await eventually("the Glaze's notification gone, the room open", seconds: 15) {
            !told.label.contains("The glaze is mixed.")
        }

        // Now the Kiln is the other room: what comes there is shown over the Glaze, and what
        // comes in the Glaze is not.
        try await ugo.send("Three coats.", to: glazeId)
        XCTAssertTrue(message("Three coats.").waitForExistence(timeout: 30), "the Glaze's message, on screen")
        try await ugo.send("Cone six.", to: kilnId)
        XCTAssertTrue(notification("Cone six.").waitForExistence(timeout: 30), "the Kiln's message, over the Glaze")
        XCTAssertFalse(notification("Three coats.").exists, "the Glaze's message, over the Glaze")
        try await eventually("the Kiln's message among the notifications", seconds: 15) {
            told.label.contains("Cone six.")
        }
        XCTAssertFalse(told.label.contains("Three coats."), "the Glaze's message among the notifications: \(told.label)")
    }

    /// What was read, or an invitation that was answered, on another device asks for nothing
    /// here any more: its notification goes by itself, as on Android. Also what came while the
    /// app slept, once it is back and has caught up. What still waits stays.
    func testWhatWasReadOrAnsweredElsewhereIsNoLongerAnnounced() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "tia\(run)"
        let tia = try await lab.register(me, "tia-secret-1", signedIn: true)
        let udo = try await lab.register("udo\(run)", "udo-secret-1", signedIn: true)
        let wheel = try await udo.createRoom(named: "Wheel \(run)", invite: [tia.userId])
        try await tia.join(wheel)

        app.launchArguments += ["--push-gateway", gateway, "--push-token", String(repeating: "f6", count: 32),
                                "--announce-arrivals", "--tell-notifications", "--announce", wheel]
        signIn(lab, me, "tia-secret-1")
        let turnOn = app.buttons["notice Turn on"]
        XCTAssertTrue(turnOn.waitForExistence(timeout: 60), "the notice that offers notifications")
        answer(turnOn, allowing: true)
        XCTAssertTrue(turnOn.waitForNonExistence(timeout: 30), "the notice, once answered")
        XCTAssertTrue(app.buttons["room Wheel \(run)"].waitForExistence(timeout: 60), "the Wheel, in the list")

        let said = try await udo.send("The wheel is free.", to: wheel)
        var invited: [String: String] = [:]
        for name in ["Kiln", "Glaze", "Shed", "Attic"] {
            invited[name] = try await udo.createRoom(named: "\(name) \(run)", invite: [tia.userId])
        }
        let told = element("notifications-told")
        // What of these the notifications say now.
        func announced() -> [String] {
            let all = told.exists ? told.label : ""
            return ["The wheel is free.", "Kiln \(run)", "Glaze \(run)", "Shed \(run)", "Attic \(run)"].filter(all.contains)
        }
        try await eventually("all five announced", seconds: 60) { announced().count == 5 }

        func ask(_ someone: Someone, _ roomId: String, _ what: String, _ body: [String: Any] = [:]) async throws {
            let room = roomId.addingPercentEncoding(withAllowedCharacters: .alphanumerics)!
            _ = try await lab.call("POST", "/_matrix/client/v3/rooms/\(room)/\(what)", body, token: someone.token)
        }
        try await ask(tia, wheel, "receipt/m.read/\(said.addingPercentEncoding(withAllowedCharacters: .alphanumerics)!)")
        try await eventually("the message read elsewhere gone", seconds: 30) {
            announced() == ["Kiln \(run)", "Glaze \(run)", "Shed \(run)", "Attic \(run)"]
        }
        try await ask(tia, invited["Kiln"]!, "join")
        try await ask(tia, invited["Glaze"]!, "leave")
        try await ask(udo, invited["Shed"]!, "kick", ["user_id": tia.userId])
        try await eventually("the three invitations answered elsewhere gone", seconds: 30) { announced() == ["Attic \(run)"] }

        // Announced while the app is off the screen, of a room where nothing waits: gone once
        // it is back. (It has no title and says "New message" alone; one like it can stand
        // there still, of a test before this one on the same simulator.)
        func unnamed() -> Int { told.label.components(separatedBy: " ¶ ").filter { $0.hasPrefix(" |  | New message |") }.count }
        let before = unnamed()
        XCUIDevice.shared.press(.home)
        let came = springboard.descendants(matching: .any)
            .matching(NSPredicate(format: "label CONTAINS[c] %@", "New message")).firstMatch
        XCTAssertTrue(came.waitForExistence(timeout: 30), "the notification while away")
        try await Task.sleep(for: .seconds(8))
        app.activate()
        XCTAssertTrue(app.buttons["room Wheel \(run)"].waitForExistence(timeout: 30), "the list, back")
        try await eventually("what was read elsewhere meanwhile gone", seconds: 45) {
            told.exists && unnamed() == before
        }
        XCTAssertEqual(announced(), ["Attic \(run)"], "the invitation that waits: \(told.label)")
    }

    /// What a notification shows is chosen on the device, in the settings under the
    /// notifications, as in Signal and WhatsApp; the app keeps it where its extension reads
    /// it. With names only: who and where, and "New message" in the words' place. With
    /// nothing: "New message" alone, without "Reply" and "Mark as read" (an answer would go
    /// to someone unseen), and a missed call without who called. What comes is said as the
    /// extension words it (`--announce-arrivals`, as in the test before), and read as the
    /// app has it from iOS (`--tell-notifications`: "title | subtitle | body | kind | ...").
    /// The ring's bar over the app still says who calls: it is not a notification.
    func testWhatANotificationShowsIsChosenOnTheDevice() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "wes\(run)"
        let wes = try await lab.register(me, "wes-secret-1", signedIn: true)
        let xia = try await lab.register("xia\(run)", "xia-secret-1", signedIn: true)
        let kiln = "Kiln \(run)"
        let glaze = "Glaze \(run)"
        let kilnId = try await xia.createRoom(named: kiln, invite: [wes.userId])
        let glazeId = try await xia.createRoomForCalls(named: glaze, invite: [wes.userId])
        try await wes.join(kilnId)
        try await wes.join(glazeId)

        app.launchArguments += ["--push-gateway", gateway, "--push-token", String(repeating: "f6", count: 32),
                                "--announce-arrivals", "--tell-notifications", "--no-microphone"]
        signIn(lab, me, "wes-secret-1")
        let turnOn = app.buttons["notice Turn on"]
        XCTAssertTrue(turnOn.waitForExistence(timeout: 60), "the notice that offers notifications")
        answer(turnOn, allowing: true)
        XCTAssertTrue(turnOn.waitForNonExistence(timeout: 30), "the notice, once answered")
        let kilnRow = app.buttons["room \(kiln)"]
        XCTAssertTrue(kilnRow.waitForExistence(timeout: 60), "the Kiln, in the list")

        // As it comes, until chosen otherwise. Names only.
        let choice = app.segmentedControls["notification-shows"]
        let means = element("notification-shows-means")
        openSettings("notifications")
        reach(choice, "what a notification shows")
        XCTAssertTrue(choice.buttons["Everything"].isSelected, "as it comes")
        XCTAssertEqual(means.label, "Notifications on this device say who wrote, where, and what.")
        choice.buttons["Name only"].tap()
        try await eventually("names only, chosen", seconds: 10) { choice.buttons["Name only"].isSelected }
        XCTAssertEqual(means.label, "Notifications on this device say who wrote and where, but not what.")
        shot("notification-shows")
        closeAccount()

        // The Kiln on screen: what comes in the Glaze is shown over it, who and where.
        tap(kilnRow, until: element("composer"), "the Kiln's conversation")
        let told = element("notifications-told")
        func shown() -> [String] { told.exists ? told.label.components(separatedBy: " ¶ ") : [] }
        try await xia.send("The glaze is mixed.", to: glazeId)
        try await eventually("the Glaze's message, with names only", seconds: 30) {
            shown().contains { $0.hasPrefix("xia\(run) in \(glaze) |  | New message | message | ") }
        }
        XCTAssertFalse(told.label.contains("The glaze is mixed."), "the words, with names only: \(told.label)")

        // Nothing: "New message", and nothing more. (Back once the Glaze's banner has gone up:
        // it stands over the way back, and on the test iPhone the rooms were not reached
        // from a touch there, 2026-12-04.)
        for _ in 0..<20 where Phone.here && Phone.somethingOver { Thread.sleep(forTimeInterval: 0.5) }
        app.navigationBars.buttons.firstMatch.tap()
        openSettings("notifications")
        reach(choice, "what a notification shows")
        XCTAssertTrue(choice.buttons["Name only"].isSelected, "kept")
        choice.buttons["Nothing"].tap()
        try await eventually("nothing, chosen", seconds: 10) { choice.buttons["Nothing"].isSelected }
        XCTAssertEqual(means.label, "Notifications on this device say only “New message” or “Incoming call”.")
        closeAccount()
        tap(kilnRow, until: element("composer"), "the Kiln's conversation")
        try await xia.send("Three coats.", to: glazeId)
        try await eventually("the Glaze's message, with nothing", seconds: 30) {
            shown().contains { $0.hasPrefix("New message |  |  |  | ") }
        }
        XCTAssertFalse(told.label.contains("Three coats."), "the words, with nothing: \(told.label)")

        // A ring in the Glaze, which runs out: its bar over the app says who calls, the
        // missed call after it does not.
        try await xia.joinCall(in: glazeId)
        try await xia.ring(in: glazeId, for: 20)
        let ring = element("ring-told")
        try await eventually("the ring", seconds: 60) { ring.exists && ring.label == "xia\(run) is calling, in \(glaze)" }
        try await eventually("the ring, over", seconds: 60) { !self.element("ring").exists }
        try await eventually("the missed call, without who", seconds: 30) {
            shown().contains { $0.hasPrefix("Missed call |  |  |  | ") }
        }
        let missed = shown().filter { $0.hasPrefix("Missed call") }
        XCTAssertFalse(missed.contains { $0.contains("xia\(run)") || $0.contains(glaze) }, "who called, with nothing: \(missed)")
        try await xia.leaveCall(in: glazeId)
    }

    private let settings = XCUIApplication(bundleIdentifier: "com.apple.Preferences")

    /// Allows Smaltino's notifications in iOS's settings, or takes them back there, as a user
    /// does outside the app: Settings → Apps → Smaltino → Notifications, the switch "Allow
    /// Notifications". The app is out of sight meanwhile. (Smaltino is found on the page of
    /// the apps by its search field: a list drawn up under a finger glides on, and a touch
    /// then only stops it.)
    private func allowInIOSSettings(_ allowed: Bool) {
        let allow = settings.switches["Allow Notifications"]
        for _ in 0..<2 where !allow.exists {
            settings.terminate()
            settings.launch()
            let apps = settings.descendants(matching: .any).matching(NSPredicate(format: "label == 'Apps'")).firstMatch
            for _ in 0..<8 where !(apps.exists && apps.isHittable) { settings.swipeUp() }
            guard settingsStep(apps, until: settings.navigationBars["Apps"]) else { continue }
            let search = settings.searchFields.firstMatch
            guard search.waitForExistence(timeout: 5) else { continue }
            search.tap()
            search.typeText("Smaltino")
            // (Smaltino's page is known by its row for notifications, which the apps' has not.)
            let ours = settings.buttons["net.oele.smaltino"]
            let notifications = settings.descendants(matching: .any).matching(NSPredicate(format: "label == 'Notifications'")).firstMatch
            guard ours.waitForExistence(timeout: 5), settingsStep(ours, until: notifications) else { continue }
            _ = settingsStep(notifications, until: allow)
        }
        guard allow.exists else {
            keepSettingsTree("settings-notifications-\(allowed ? "allowing" : "taking-back")")
            return XCTFail("the switch \"Allow Notifications\" in iOS's settings")
        }
        let wanted = allowed ? "1" : "0"
        for _ in 0..<3 where allow.value as? String != wanted {
            // The switch inside the row, where iOS has one; the row's right end otherwise.
            let inner = allow.switches.firstMatch
            if inner.exists { inner.tap() } else { allow.coordinate(withNormalizedOffset: CGVector(dx: 0.92, dy: 0.5)).tap() }
            _ = XCTWaiter().wait(for: [XCTNSPredicateExpectation(predicate: NSPredicate(format: "value == %@", wanted), object: allow)],
                                 timeout: 5)
        }
        XCTAssertEqual(allow.value as? String, wanted, "notifications \(allowed ? "allowed" : "taken back") in iOS's settings")
        shot(allowed ? "ios-settings-allowed" : "ios-settings-taken-back")
    }

    /// Touches `row` of the Settings, once it stands still, until `then` is there.
    private func settingsStep(_ row: XCUIElement, until then: XCUIElement) -> Bool {
        for _ in 0..<3 where !then.exists {
            Thread.sleep(forTimeInterval: 1.5)
            guard row.exists else { break }
            row.tap()
            if then.waitForExistence(timeout: 5) { return true }
        }
        return then.exists
    }

    /// The Settings' elements, as a file beside the pictures, for a page that was not found.
    private func keepSettingsTree(_ name: String) {
        guard let folder = ProcessInfo.processInfo.environment["SMALTINO_SHOTS"], !folder.isEmpty else { return }
        let url = URL(fileURLWithPath: folder, isDirectory: true)
        try? FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
        try? settings.debugDescription.write(to: url.appendingPathComponent("\(name).txt"), atomically: true, encoding: .utf8)
    }

    /// The app in front again, from iOS's settings; started anew where iOS stopped it.
    private func backInFront(_ room: XCUIElement) {
        settings.terminate()
        if app.state == .notRunning {
            app.launchArguments.removeAll { $0 == "--forget-everything" }
            app.launch()
        } else {
            app.activate()
        }
        XCTAssertTrue(app.wait(for: .runningForeground, timeout: 30), "the app, in front again")
        XCTAssertTrue(room.waitForExistence(timeout: 60), "the rooms, in front again")
    }

    /// Whether the switch for notifications in the app's settings is on: looked at, and the
    /// rooms shown again.
    private func switchedOn() -> Bool {
        openSettings("notifications")
        let on = isOn(toggle("notify"))
        closeAccount()
        return on
    }

    /// Taken back in iOS's settings, not in the app: in front again, the app sees it, and the
    /// homeserver forgets how to wake this device, as when notifications are switched off in
    /// the app. The app's switch says they are off, and iOS is not asked again. Allowed there
    /// again, the device is registered anew: the user did not switch them off. And taken back
    /// while the app was not running, the pusher goes at its start.
    func testNotificationsTakenBackInIOSSettingsTakeThePusherAway() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "ivo\(run)"
        let ivo = try await lab.register(me, "ivo-secret-1", signedIn: true)
        let room = "Kiln \(run)"
        _ = try await ivo.createRoom(named: room, invite: [])
        let token = String(repeating: "d4", count: 32)

        app.launchArguments += ["--push-gateway", gateway, "--push-token", token]
        signIn(lab, me, "ivo-secret-1")
        let turnOn = app.buttons["notice Turn on"]
        XCTAssertTrue(turnOn.waitForExistence(timeout: 60), "the notice that offers notifications")
        answer(turnOn, allowing: true)
        XCTAssertTrue(turnOn.waitForNonExistence(timeout: 30), "the notice, once answered")
        try await eventually("the homeserver knows how to wake this device") { try await self.woken(ivo) == [token] }
        let row = app.buttons["room \(room)"]
        XCTAssertTrue(row.waitForExistence(timeout: 60), "the room, in the list")
        XCTAssertTrue(switchedOn(), "the switch, on")

        // Taken back in iOS's settings: in front again, the pusher goes; the switch says off;
        // nothing is asked of iOS, nor offered above the rooms. (Allowed again at the end,
        // whatever happens, for the tests that run on this simulator after it.)
        addTeardownBlock { MainActor.assumeIsolated { self.allowInIOSSettings(true) } }
        allowInIOSSettings(false)
        backInFront(row)
        try await eventually("no pusher once taken back in iOS's settings") { try await self.woken(ivo).isEmpty }
        XCTAssertFalse(springboard.buttons["Allow"].waitForExistence(timeout: 3), "iOS asked again")
        XCTAssertFalse(turnOn.exists, "offered again above the rooms")
        XCTAssertFalse(switchedOn(), "the switch, once taken back in iOS's settings")
        shot("notifications-taken-back")

        // Allowed there again: registered anew, the switch on.
        allowInIOSSettings(true)
        backInFront(row)
        try await eventually("the pusher again, allowed in iOS's settings") { try await self.woken(ivo) == [token] }
        XCTAssertTrue(switchedOn(), "the switch, allowed again")

        // Taken back while the app was not running: gone at its start.
        app.terminate()
        allowInIOSSettings(false)
        app.launchArguments = ["--push-gateway", gateway, "--push-token", token]
        app.launch()
        XCTAssertTrue(row.waitForExistence(timeout: 60), "the room, after a restart")
        try await eventually("no pusher after a start with notifications taken back") { try await self.woken(ivo).isEmpty }
        XCTAssertFalse(springboard.buttons["Allow"].waitForExistence(timeout: 3), "iOS asked again at the start")
        XCTAssertFalse(switchedOn(), "the switch, after the start")
    }

    /// Each choice survives a restart. A silent ringtone still shows who calls,
    /// and the first missed call, which ordinarily has a sound, is silent too.
    func testMessageSoundAndCallRingtoneAreChosenSeparatelyOnThisDevice() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "ada\(run)"
        let mine = try await lab.register(me, "ada-secret-1", signedIn: true)
        let bea = try await lab.register("bea\(run)", "bea-secret-1", signedIn: true)
        let roomId = try await bea.createConversationForCalls(with: mine.userId, encrypted: false)
        try await mine.join(roomId)
        try await bea.send("The kiln is ready.", to: roomId)

        app.launchArguments += ["--push-gateway", gateway, "--push-token", String(repeating: "a7", count: 32),
                                "--tell-notifications", "--no-microphone"]
        signIn(lab, me, "ada-secret-1")
        let turnOn = app.buttons["notice Turn on"]
        XCTAssertTrue(turnOn.waitForExistence(timeout: 60))
        answer(turnOn, allowing: true)
        XCTAssertTrue(turnOn.waitForNonExistence(timeout: 30))
        let row = app.buttons["room bea\(run)"]
        XCTAssertTrue(row.waitForExistence(timeout: 60))

        let messages = app.segmentedControls["message-sound"]
        let calls = app.segmentedControls["call-ringtone"]
        openSettings("notifications")
        reach(calls, "the two sound choices")
        XCTAssertTrue(messages.buttons["Default"].isSelected)
        XCTAssertTrue(calls.buttons["Default"].isSelected)
        shot("sounds-default")
        messages.buttons["Silent"].tap()
        try await eventually("silent messages alone", seconds: 10) {
            messages.buttons["Silent"].isSelected && calls.buttons["Default"].isSelected
        }
        shot("silent-messages")
        calls.buttons["Silent"].tap()
        try await eventually("both silent", seconds: 10) {
            messages.buttons["Silent"].isSelected && calls.buttons["Silent"].isSelected
        }
        closeAccount()
        app.terminate()
        app.launchArguments.removeAll { $0 == "--forget-everything" }
        app.launch()
        XCTAssertTrue(row.waitForExistence(timeout: 60))
        openSettings("notifications")
        reach(calls, "the sound choices after a restart")
        XCTAssertTrue(messages.buttons["Silent"].isSelected)
        XCTAssertTrue(calls.buttons["Silent"].isSelected)
        messages.buttons["Default"].tap()
        try await eventually("only the call ringtone silent", seconds: 10) {
            messages.buttons["Default"].isSelected && calls.buttons["Silent"].isSelected
        }
        shot("silent-calls")
        closeAccount()

        try await bea.joinCall(in: roomId)
        try await bea.ring(in: roomId, for: 90)
        let ring = element("ring-told")
        try await eventually("the incoming call", seconds: 60) { ring.exists && ring.label == "bea\(run) is calling" }
        try await bea.leaveCall(in: roomId)
        try await eventually("the ring gone", seconds: 60) { !self.element("ring").exists }
        let told = element("notifications-told")
        try await eventually("missed without a sound") {
            told.exists && told.label.contains("Missed call |  | bea\(run) |  | silent | ")
        }
    }

    func testNoToTheOfferIsRememberedAndTellsTheHomeserverNothing() async throws {
        let lab = try Lab()
        let me = "uma\(Lab.run)"
        let uma = try await lab.register(me, "uma-secret-1", signedIn: true)

        app.launchArguments += ["--push-gateway", gateway, "--push-token", String(repeating: "c3", count: 32)]
        signIn(lab, me, "uma-secret-1")
        let turnOn = app.buttons["notice Turn on"]
        XCTAssertTrue(turnOn.waitForExistence(timeout: 60), "the notice that offers notifications")
        answer(app.buttons["dismiss Turn on"])
        XCTAssertTrue(turnOn.waitForNonExistence(timeout: 10), "the notice, once dismissed")

        app.terminate()
        app.launchArguments = ["--push-gateway", gateway, "--push-token", String(repeating: "c3", count: 32)]
        app.launch()
        XCTAssertTrue(app.buttons["account"].waitForExistence(timeout: 60), "the rooms, after a restart")
        XCTAssertFalse(turnOn.waitForExistence(timeout: 3), "not offered again")
        let none = try await woken(uma)
        XCTAssertEqual(none, [], "no pusher for whoever said no")
    }
}

private extension Someone {
    /// Deletes the event `eventId` of the room `roomId`, at once: before a device that is
    /// woken for it can ask for it.
    func deleteBeforeItIsAnnounced(_ eventId: String, in roomId: String) async throws {
        let plain = CharacterSet.alphanumerics.union(CharacterSet(charactersIn: "-._~"))
        let room = roomId.addingPercentEncoding(withAllowedCharacters: plain)!
        let event = eventId.addingPercentEncoding(withAllowedCharacters: plain)!
        _ = try await lab.call("PUT", "/_matrix/client/v3/rooms/\(room)/redact/\(event)/\(UUID().uuidString)", [:], token: token)
    }
}

/// Listens to a timeline and does nothing with it: the peer only writes.
private final class PushUnheard: TimelineListener, @unchecked Sendable {
    func onUpdate(items: [TimelineItem]) {}
}
