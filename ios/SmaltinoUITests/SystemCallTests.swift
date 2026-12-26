import XCTest

/// Calls on the iPhone's own call screen (ios/Smaltino/SystemCalls.swift), as far as a simulator
/// has them: its iOS has no such screen, and hands the app no ring from the extension. Both are
/// stood in for (`StandInCallScreen`): the ring as the extension hands it over, as the app starts
/// for it, and what the user does on the screen. What the app says to the screen is read from
/// its own note of it (`call-screen-told`). That iOS itself wakes the app, shows the ring and
/// gives the call its sound is for a device (PhoneCallScreenTests).
///
/// The rings and the calls are real ones at the lab server. Those with sound need its SFU.
final class SystemCallTests: RoomTest {
    /// What eva, rung by fay in a conversation of two, has for a test.
    private struct Rung {
        let run: String
        let eva: Someone
        let fay: Someone
        let roomId: String
        var caller: String { "fay\(run)" }
    }

    /// Eva signed in, and the app ended: as it is when a ring comes hours later. Encrypted where
    /// a test is about sound: what a call says of who is heard it knows from their decryption.
    /// `silent`: she chose that calls make no sound on this device. `notified`: iOS lets the app
    /// notify her, which it is asked for here: without that it shows no ring, and whether it lets
    /// the app already depends on what ran on the simulator before.
    private func evaAway(encrypted: Bool = false, silent: Bool = false, notified: Bool = false) async throws -> Rung {
        let lab = try Lab()
        let run = Lab.run
        let eva = try await lab.register("eva\(run)", "eva-secret-1", signedIn: true)
        let fay = try await lab.register("fay\(run)", "fay-secret-1", signedIn: true)
        let roomId = try await fay.createConversationForCalls(with: eva.userId, encrypted: encrypted)
        try await eva.join(roomId)
        try await fay.send("the wheel is free", to: roomId)
        app.launchArguments += ["--tell-notifications", "--no-microphone"]
        if notified {
            app.launchArguments += ["--push-gateway", "https://push.invalid/_matrix/push/v1/notify",
                                    "--push-token", String(repeating: "c7", count: 32)]
        }
        signIn(lab, "eva\(run)", "eva-secret-1")
        XCTAssertTrue(app.buttons["room fay\(run)"].waitForExistence(timeout: 60), "the conversation with fay")
        if notified { try await turnNotificationsOn(eva) }
        if silent {
            openSettings("notifications")
            let calls = app.segmentedControls["call-ringtone"]
            reach(calls, "the choice of a ringtone")
            calls.buttons["Silent"].tap()
            try await eventually("no ringtone, chosen", seconds: 10) { calls.buttons["Silent"].isSelected }
            closeAccount()
        }
        app.terminate()
        return Rung(run: run, eva: eva, fay: fay, roomId: roomId)
    }

    /// Starts the app for the ring `event` of `rung`, `seconds` long, with the user (and iOS)
    /// doing `does` (`StandInCallScreen`). When it was started.
    @discardableResult
    private func started(for event: String, of rung: Rung, _ does: String, when: String = "start", seconds: Int = 90,
                         also: [String] = []) -> Double {
        let at = Date().timeIntervalSince1970
        app.launchArguments = ["--mute", "--tell-notifications", "--no-microphone", "--call-screen-stand-in", does,
                               "--call-screen-ring", when, rung.eva.userId, rung.roomId, event, rung.caller, "\(seconds)"] + also
        app.launch()
        return at
    }

    /// What was said between the app and the call screen since `start`: each without its call.
    private func said(since start: Double) -> [(at: Double, what: String)] {
        let told = element("call-screen-told")
        guard told.exists else { return [] }
        return told.label.components(separatedBy: " ¶ ").compactMap { line in
            let parts = line.split(separator: " ").map(String.init)
            guard parts.count >= 3, let at = Double(parts[0]), at >= start - 0.01 else { return nil }
            return (at, parts[1..<(parts.count - 1)].joined(separator: " "))
        }
    }

    private func words(since start: Double) -> [String] { said(since: start).map(\.what) }

    /// Waits until `what` was said since `start`; when.
    @discardableResult
    private func saying(_ what: String, since start: Double, seconds: Double = 30, _ why: String) async throws -> Double {
        let until = Date().addingTimeInterval(seconds)
        while Date() < until {
            if let line = said(since: start).first(where: { $0.what == what }) { return line.at }
            try await Task.sleep(for: .milliseconds(300))
        }
        XCTFail("not within \(Int(seconds)) s: \(why) (\"\(what)\"); said was: \(words(since: start))")
        return 0
    }

    /// A ring on the call screen ends there however it ends: given up by the one who called,
    /// answered or declined on another device, declined there, or run out with nobody to ask what
    /// became of it. The app was started for each, and reports the ring before anything else. It
    /// never rings itself for one that is on the call screen.
    func testARingOnTheCallScreenEndsHoweverItEnds() async throws {
        let rung = try await evaAway()
        let (eva, fay, roomId) = (rung.eva, rung.fay, rung.roomId)

        // Given up.
        try await fay.joinCall(in: roomId)
        var event = try await fay.ring(in: roomId, for: 90)
        var start = started(for: event, of: rung, "-")
        let pushed = try await saying("push", since: start, "the ring handed to the app")
        let asked = try await saying("ring \(rung.caller)", since: start, "the ring reported")
        XCTAssertLessThan(asked - pushed, 0.1, "the ring reported at once, whatever else the app has to do")
        try await saying("ringing", since: start, "the ring, on the call screen")
        XCTAssertTrue(app.buttons["room \(rung.caller)"].waitForExistence(timeout: 60), "the rooms")
        for _ in 0..<10 {
            XCTAssertFalse(element("ring").exists, "the app itself, ringing beside the call screen")
            try await Task.sleep(for: .milliseconds(400))
        }
        XCTAssertFalse(words(since: start).contains { $0.hasPrefix("over") }, "still ringing: \(words(since: start))")
        var done = Date().timeIntervalSince1970
        try await fay.leaveCall(in: roomId)
        var over = try await saying("over ended", since: start, "the ring over, given up")
        NSLog("smaltino-test: given up, over after %.1f s", over - done)
        XCTAssertLessThan(over - done, 8, "the ring over soon after it was given up")
        app.terminate()

        // Answered on another device of hers.
        try await fay.joinCall(in: roomId)
        event = try await fay.ring(in: roomId, for: 90)
        start = started(for: event, of: rung, "-")
        try await saying("ringing", since: start, "the ring, on the call screen")
        try await Task.sleep(for: .seconds(2))
        done = Date().timeIntervalSince1970
        try await eva.joinCall(in: roomId)
        over = try await saying("over answeredElsewhere", since: start, "the ring over, answered elsewhere")
        NSLog("smaltino-test: answered elsewhere, over after %.1f s", over - done)
        XCTAssertLessThan(over - done, 8, "the ring over soon after it was answered elsewhere")
        app.terminate()
        try await eva.leaveCall(in: roomId)

        // Declined on another device of hers, after a while: it rings on until then, though the
        // app catches up with all that went before it.
        event = try await fay.ring(in: roomId, for: 90)
        start = started(for: event, of: rung, "-")
        try await saying("ringing", since: start, "the ring, on the call screen")
        try await Task.sleep(for: .seconds(8))
        XCTAssertFalse(words(since: start).contains { $0.hasPrefix("over") }, "over before anyone did anything: \(words(since: start))")
        done = Date().timeIntervalSince1970
        try await eva.declineRing(event, in: roomId)
        over = try await saying("over declinedElsewhere", since: start, "the ring over, declined elsewhere")
        NSLog("smaltino-test: declined elsewhere, over after %.1f s", over - done)
        XCTAssertLessThan(over - done, 8, "the ring over soon after it was declined elsewhere")
        app.terminate()

        // Declined on the call screen: fay is told.
        event = try await fay.ring(in: roomId, for: 90)
        start = started(for: event, of: rung, "decline@2")
        try await saying("user ends", since: start, "declined on the call screen")
        try await eventually("fay told that she declined, on the call screen", seconds: 60) {
            try await fay.declines(of: event, in: roomId).contains(eva.userId)
        }
        XCTAssertFalse(element("ring").exists, "a ring that was declined, ringing")
        XCTAssertFalse(element("in-call-bar").exists, "in no call")
        app.terminate()
        try await fay.leaveCall(in: roomId)

        // Of a ring that nobody knows anything of, the homeserver least: over by the clock.
        start = started(for: "$nobody-knows-\(rung.run)", of: rung, "-", seconds: 9)
        let ringing = try await saying("ringing", since: start, "a ring nobody knows, on the call screen")
        over = try await saying("over ranOut", since: start, "the ring over by itself")
        XCTAssertEqual(over - ringing, 9, accuracy: 2, "over at its end")
        app.terminate()

        // One that came too late is told of, as iOS wants of every push, and over at once.
        start = started(for: "$too-late-\(rung.run)", of: rung, "-", seconds: 0)
        try await saying("over ranOut", since: start, "a ring that came too late")
        XCTAssertTrue(words(since: start).contains { $0.hasPrefix("ring ") }, "told of all the same: \(words(since: start))")
    }

    /// Where iOS does not take a ring onto its call screen, the ring is a notification with its
    /// two answers, as before there was a call screen; where the user's Focus keeps it quiet,
    /// nothing is shown. In front, the app rings itself, and the call screen hears nothing of
    /// it; where iOS insists on a call to be told of there (before iOS 26.4), that alone rings.
    func testARingTheCallScreenDoesNotTakeIsANotificationAndInFrontTheAppRings() async throws {
        let rung = try await evaAway(notified: true)
        let (fay, roomId) = (rung.fay, rung.roomId)
        try await fay.joinCall(in: roomId)
        let event = try await fay.ring(in: roomId, for: 90)

        var start = started(for: event, of: rung, "refuse")
        let shown = element("notifications-told")
        try await eventually("the ring's notification, or the app's own ring") {
            self.element("ring").exists || shown.label.contains("\(rung.caller) is calling")
        }
        XCTAssertTrue(words(since: start).contains("ring \(rung.caller)"), "asked first: \(words(since: start))")
        try await saying("(its notification, with its ringtone)", since: start, "heard, where a ringtone is chosen")
        app.terminate()

        start = started(for: event, of: rung, "quiet")
        try await saying("ring \(rung.caller)", since: start, "asked first")
        app.terminate()

        // In front: no word to the call screen, and the app rings.
        start = started(for: event, of: rung, "-", when: "front")
        try await saying("push (in front)", since: start, "the ring handed to the app in front")
        try await eventually("the app's own ring, in front") { self.element("ring").exists }
        try await Task.sleep(for: .seconds(2))
        XCTAssertFalse(words(since: start).contains { $0.hasPrefix("ring") }, "no word of it to the call screen: \(words(since: start))")
        XCTAssertTrue(element("ring").exists, "the app rings on")
        app.terminate()
        try await fay.leaveCall(in: roomId)
    }

    /// Where the user chose that calls make no sound on this device, neither does the call
    /// screen, nor the notification where iOS does not take the ring.
    func testWithoutARingtoneTheCallScreenAndTheNotificationAreSilent() async throws {
        let rung = try await evaAway(silent: true, notified: true)
        let (fay, roomId) = (rung.fay, rung.roomId)
        try await fay.joinCall(in: roomId)
        let event = try await fay.ring(in: roomId, for: 90)

        var start = started(for: event, of: rung, "-")
        try await saying("ringing silently", since: start, "on the call screen without a sound")
        app.terminate()

        // (As it was given to iOS: with the app in front, which rings itself, it goes again
        // before a test can read it there.)
        start = started(for: event, of: rung, "refuse")
        try await saying("ring \(rung.caller)", since: start, "asked first")
        try await saying("(its notification, silent)", since: start, "the notification without a sound")
        app.terminate()
        try await fay.leaveCall(in: roomId)
    }

    /// In China the app may have no call screen: rings and calls are the app's own there.
    func testInChinaThereIsNoCallScreen() async throws {
        let rung = try await evaAway()
        try await rung.fay.joinCall(in: rung.roomId)
        let event = try await rung.fay.ring(in: rung.roomId, for: 90)
        let start = started(for: event, of: rung, "answer@1", also: ["-AppleLanguages", "(en)", "-AppleLocale", "en_CN"])
        try await saying("not in this region", since: start, "no call screen in China")
        try await eventually("the app's own ring") { self.element("ring").exists }
        // (Beside what the core heard, in brackets.)
        XCTAssertEqual(words(since: start).filter { !$0.hasPrefix("(") }, ["not in this region"])
        try await rung.fay.leaveCall(in: rung.roomId)
    }

    /// Answered on the call screen, by an app that was started for the ring: the call is joined and
    /// iOS told so only then; it has its sound once iOS gives it. Muted, held, taken up again
    /// and ended on the call screen, the call follows.
    func testARingAnsweredOnTheCallScreenIsTheCall() async throws {
        try needsTheSfu()
        let rung = try await evaAway(encrypted: true)
        let lab = try Lab()
        let fays = try await Peer.signIn(lab, rung.caller, "fay-secret-1")
        let atFay = CallSeen()
        // (Her device has only just signed in: until it knows of the room, a call there is over
        // at once.)
        var calling: CallSession!
        for _ in 0..<20 {
            calling = CallSession(client: fays.client, roomId: rung.roomId, roomName: "eva", encrypted: true, standIn: true) { atFay.state = $0 }
            calling.start()
            try await Task.sleep(for: .seconds(1))
            if atFay.state?.over != true { break }
        }
        var event: String?
        try await eventually("fay's ring at the server", seconds: 60) {
            event = try await rung.fay.latestRing(in: rung.roomId)
            return event != nil
        }
        // (Long enough after the answer for each to be seen.)
        let start = started(for: event!, of: rung, "answer@1,mute@25,unmute@32,hold@39,unhold@49,end@70")
        let answered = try await saying("user answers", since: start, "answered")
        let joined = try await saying("answer fulfilled", since: start, seconds: 40, "the call joined")
        NSLog("smaltino-test: joined %.1f s after the answer", joined - answered)
        XCTAssertTrue(element("call-screen").waitForExistence(timeout: 30), "the call's own screen, in the app")
        let told = element("call-told")
        try await eventually("fay in the call, heard", seconds: 20) {
            told.label == "In the call with \(rung.caller)." && self.value(of: told).contains("heard")
        }
        try await atFay.eventually("eva heard at fay", seconds: 20, in: self) { atFay.state?.heard.isEmpty == false }
        XCTAssertFalse(element("ring").exists, "nothing rings")
        let microphone = element("call-microphone")
        try await saying("user mutes", since: start, seconds: 40, "muted on the call screen")
        try await eventually("the microphone silent in the app", seconds: 6) { microphone.label == "Unmute the microphone" }
        try await saying("user unmutes", since: start, seconds: 20, "unmuted on the call screen")
        try await eventually("the microphone heard again", seconds: 6) { microphone.label == "Mute the microphone" }
        try await saying("held", since: start, seconds: 20, "held")
        try await eventually("the call on hold, in the app", seconds: 6) { told.label == "The call is on hold." }
        XCTAssertEqual(microphone.label, "Mute the microphone", "what is wanted of the microphone stays")
        shot("call-on-hold")
        try await saying("taken up", since: start, seconds: 30, "taken up again")
        try await eventually("the call again", seconds: 6) { told.label == "In the call with \(rung.caller)." }
        try await Task.sleep(for: .seconds(5))
        XCTAssertEqual(atFay.state?.members.count, 2, "eva still in the call, at fay: \(atFay)")
        try await saying("user ends", since: start, seconds: 40, "ended on the call screen")
        try await eventually("the call left in the app", seconds: 10) { !self.element("call-screen").exists }
        try await atFay.eventually("eva out of the call, at fay", in: self) {
            atFay.state?.over == true || atFay.state?.members.count == 1
        }
        calling.leave()
    }

    /// A ring for an account that is not the one on screen is on the call screen as any other;
    /// answered there, its account comes on screen, and it is that account that is in the call.
    func testARingForAnAccountNotOnScreenIsAnsweredAsThatAccount() async throws {
        try needsTheSfu()
        let rung = try await evaAway()
        let lab = try Lab()
        let gil = try await lab.register("gil\(rung.run)", "gil-secret-1", signedIn: true)
        app.launchArguments = app.launchArguments.filter { $0 != "--forget-everything" }
        app.launch()
        openSettings("account")
        let add = element("add-account")
        reach(add, "the way to add an account")
        add.tap()
        let server = app.textFields["server"]
        XCTAssertTrue(server.waitForExistence(timeout: 30), "the sign-in form")
        server.tap()
        server.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: 80) + lab.url)
        app.textFields["username"].tap()
        app.textFields["username"].typeText("gil\(rung.run)")
        app.secureTextFields["password"].tap()
        app.secureTextFields["password"].typeText("gil-secret-1")
        app.buttons["sign-in"].tap()
        XCTAssertTrue(server.waitForNonExistence(timeout: 60), "the sign-in form, gone")
        notNowToSavingThePassword()
        app.terminate()

        try await rung.fay.joinCall(in: rung.roomId, through: try await lab.callService())
        let event = try await rung.fay.ring(in: rung.roomId, for: 90)
        let start = started(for: event, of: rung, "answer@8")
        try await saying("ringing", since: start, "the ring, on the call screen")
        try await Task.sleep(for: .seconds(5))
        XCTAssertFalse(app.buttons["room \(rung.caller)"].exists, "eva's rooms, before she answers")
        XCTAssertFalse(element("ring").exists, "the app itself, ringing beside the call screen")
        try await saying("answer fulfilled", since: start, seconds: 60, "the call joined")
        XCTAssertTrue(element("call-screen").waitForExistence(timeout: 30), "the call's own screen, in the app")
        try await eventually("eva in the call, at the server") { try await rung.fay.inCall(rung.eva.userId, in: rung.roomId) }
        let gilIn = try await rung.fay.inCall(gil.userId, in: rung.roomId)
        XCTAssertFalse(gilIn, "the account that was on screen, in a call it was not asked into")
        element("call-leave").tap()
        try await saying("leave", since: start, "left on the call screen too")
        try await rung.fay.leaveCall(in: rung.roomId)
    }

    /// A video call is one on the call screen too: rung by video, answered there with the camera
    /// off here; and begun by video in the app, in a conversation of two, with it on.
    func testAVideoCallIsOneOnTheCallScreen() async throws {
        try needsTheSfu()
        let rung = try await evaAway(encrypted: true)
        try await rung.eva.setAccountData("m.direct", [rung.fay.userId: [rung.roomId]])
        try await rung.fay.joinCall(in: rung.roomId, through: try await Lab().callService())
        let event = try await rung.fay.ring(in: rung.roomId, for: 90)
        let start = started(for: event, of: rung, "answer@3", also: ["--call-screen-ring-video"])
        try await saying("ring \(rung.caller) (video)", since: start, "a video call on the call screen")
        try await saying("answer fulfilled", since: start, seconds: 60, "the call joined")
        XCTAssertTrue(element("call-screen").waitForExistence(timeout: 30), "the call's own screen, in the app")
        XCTAssertEqual(element("call-camera").label, "Turn the camera on", "the camera off until it is turned on here")
        element("call-leave").tap()
        try await saying("leave", since: start, "left on the call screen too")
        try await rung.fay.leaveCall(in: rung.roomId)

        // Begun here, by video and then by voice.
        for (way, words) in [("call-video", " (video)"), ("call-voice", "")] {
            let begin = element(way)
            XCTAssertTrue(begin.waitForExistence(timeout: 60), "the way into a call: \(way)")
            let began = Date().timeIntervalSince1970
            begin.tap()
            XCTAssertTrue(element("call-screen").waitForExistence(timeout: 30), "the call's own screen")
            try await saying("begin \(rung.caller)\(words)", since: began, "the call, told to the call screen")
            element("call-leave").tap()
            try await eventually("the call left") { !self.element("call-screen").exists }
        }
    }

    /// A call begun in the app is on the call screen too: begun, connected once the other is in
    /// it, muted and left with the app's own buttons. Where iOS does not take it, or never gives
    /// it its sound, the call goes on all the same, and both hear each other.
    func testACallBegunInTheAppIsOnTheCallScreen() async throws {
        try needsTheSfu()
        let rung = try await evaAway(encrypted: true)
        let lab = try Lab()
        let fays = try await Peer.signIn(lab, rung.caller, "fay-secret-1")
        for does in ["-", "soundless", "refuse"] {
            let start = Date().timeIntervalSince1970
            app.launchArguments = ["--mute", "--tell-notifications", "--no-microphone", "--call-screen-stand-in", does]
            app.launch()
            // (The app opens where it was: with the conversation, from the second time on.)
            let row = app.buttons["room \(rung.caller)"]
            let begin = element("call-start")
            try await eventually("the rooms, or the conversation with fay", seconds: 60) { row.exists || begin.exists }
            if !begin.exists { tap(row, until: begin, "the conversation, with the way into a call") }
            begin.tap()
            XCTAssertTrue(element("call-screen").waitForExistence(timeout: 30), "the call's own screen")
            let told = element("call-told")
            try await eventually("the SFU reached") { self.value(of: told).contains("connected") }
            try await saying("begin \(rung.caller)", since: start, "the call, told to the call screen")
            XCTAssertFalse(words(since: start).contains("connected"), "not connected while fay is called")
            let atFay = CallSeen()
            let answering = CallSession(client: fays.client, roomId: rung.roomId, roomName: "eva", encrypted: true, standIn: true) { atFay.state = $0 }
            answering.start()
            try await eventually("fay heard (\(does))", seconds: 60) { self.value(of: told).contains("heard") }
            try await atFay.eventually("eva heard at fay (\(does))", seconds: 60, in: self) { atFay.state?.heard.isEmpty == false }
            if does != "refuse" { try await saying("connected", since: start, "connected, with fay in it") }
            let microphone = element("call-microphone")
            microphone.tap()
            try await eventually("the microphone silent") { microphone.label == "Unmute the microphone" }
            if does != "refuse" { try await saying("mute", since: start, "muted on the call screen too") }
            microphone.tap()
            try await eventually("the microphone heard again") { microphone.label == "Mute the microphone" }
            element("call-leave").tap()
            try await eventually("the call left") { !self.element("call-screen").exists }
            if does == "refuse" {
                XCTAssertEqual(words(since: start), ["begin \(rung.caller)"], "no more to a call screen that did not take the call")
            } else {
                try await saying("leave", since: start, "left on the call screen too")
            }
            answering.leave()
            try await atFay.eventually("fay out of the call", in: self) { atFay.state?.over == true }
            app.terminate()
        }
    }

    // MARK: helpers

    private func value(of element: XCUIElement) -> String {
        element.exists ? (element.value as? String) ?? "" : ""
    }

    /// Skips where the lab server has no SFU (the lab Synapse).
    private func needsTheSfu() throws {
        guard let port = ProcessInfo.processInfo.environment["SMALTINO_SFU"], !port.isEmpty else {
            throw XCTSkip("no SFU at this lab server: calls with sound are tried against the lab asaroton")
        }
    }
}

extension Someone {
    /// Declines the ring `eventId` in `roomId`, as another device of this account does (MSC4310).
    func declineRing(_ eventId: String, in roomId: String) async throws {
        let room = roomId.addingPercentEncoding(withAllowedCharacters: .alphanumerics) ?? roomId
        _ = try await lab.call("PUT", "/_matrix/client/v3/rooms/\(room)/send/org.matrix.msc4310.rtc.decline/\(UUID().uuidString)", [
            "m.relates_to": ["rel_type": "m.reference", "event_id": eventId],
        ], token: token)
    }

    /// The latest word of a call that rings (MSC4075), among the room's last events, for a test
    /// in whose encrypted room nothing else is encrypted; nil where there is none.
    func latestRing(in roomId: String) async throws -> String? {
        let room = roomId.addingPercentEncoding(withAllowedCharacters: .alphanumerics) ?? roomId
        let answer = try await lab.call("GET", "/_matrix/client/v3/rooms/\(room)/messages?dir=b&limit=20", token: token)
        let events = answer["chunk"] as? [[String: Any]] ?? []
        return events.first { $0["type"] as? String == "m.room.encrypted" }?["event_id"] as? String
    }
}
